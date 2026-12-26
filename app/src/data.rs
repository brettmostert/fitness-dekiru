//! App state that isn't UI: where files live, the store, and cached lists for the screens.

use dekiru_core::model::{Equipment, Exercise, Library, Plan, Routine, Workout};
use dekiru_store::{LibraryEntry, PlanInfo, RunSummary, Store};
use std::path::{Path, PathBuf};

const BUNDLED_PLAN: &str = "plans/kb-12wk-8-24.kbplan.json";
const LIBRARY: &str = "library/exercises.json";

/// The app's assets: inside the bundle when packaged, else the repo's `assets/` folder.
pub fn assets_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("DEKIRU_ASSETS").filter(|d| !d.is_empty()) {
        return dir.into();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(res) = exe.parent().and_then(Path::parent).map(|c| c.join("Resources/assets"))
        && res.is_dir()
    {
        return res;
    }
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../assets"))
}

pub fn db_path() -> PathBuf {
    if let Ok(p) = std::env::var("DEKIRU_DB") {
        return p.into();
    }
    let Some(dirs) = rune::dirs::AppDirs::new(APP_ID) else { return PathBuf::from(DB) };
    let dir = dirs.data().to_path_buf();
    move_old_data(&dir);
    std::fs::create_dir_all(&dir).ok();
    dir.join(DB)
}

/// The app's id: its data folder, and the macOS bundle identifier (`tools/bundle-macos.sh`).
pub const APP_ID: &str = "app.dekiru";
const DB: &str = "dekiru.db";

/// The app was called Kettlebell before it was Dekiru: its folder (database, downloaded models,
/// voice log) moves to the new name the first time Dekiru starts, if there's nothing there yet.
fn move_old_data(dir: &Path) {
    let Some(old) = rune::dirs::AppDirs::new("com.kettlebell.coach").map(|d| d.data().to_path_buf()) else { return };
    if dir.exists() || !old.is_dir() {
        return;
    }
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    if std::fs::rename(&old, dir).is_err() {
        return;
    }
    for ext in ["", "-wal", "-shm"] {
        let from = dir.join(format!("kettlebell.db{ext}"));
        if from.exists() {
            std::fs::rename(&from, dir.join(format!("{DB}{ext}"))).ok();
        }
    }
}

pub struct Data {
    pub store: Store,
    pub assets: PathBuf,
    pub plans: Vec<PlanInfo>,
    pub plan: Option<Plan>,
    /// Every plan in full, for the Plans table.
    pub all_plans: Vec<Plan>,
    pub done: Vec<u32>,
    pub library: Vec<LibraryEntry>,
    pub equipment: Vec<Equipment>,
    pub routines: Vec<Routine>,
    /// Stages in cycle order.
    pub stages: Vec<dekiru_core::model::Stage>,
    pub workouts: Vec<Workout>,
    pub history: Vec<RunSummary>,
    /// Each finished run's sets, by run id, loaded with the history.
    pub run_sets: std::collections::HashMap<String, Vec<dekiru_core::player::SetRow>>,
}

impl Data {
    /// Opens the database, loads the built-in library, and on first launch imports the
    /// bundled 12-week plan and records the 8 kg bell (the only one owned at the start).
    pub fn open() -> Result<Data, String> {
        Self::open_at(&db_path())
    }

    pub fn open_at(db: &Path) -> Result<Data, String> {
        let assets = assets_dir();
        let mut store = Store::open(db).map_err(|e| e.to_string())?;
        let lib: Library = read_json(&assets.join(LIBRARY))?;
        store.seed_library(&lib).map_err(|e| e.to_string())?;
        if store.plans().map_err(|e| e.to_string())?.is_empty() {
            let plan: Plan = read_json(&assets.join(BUNDLED_PLAN))?;
            store.import_plan(&plan).map_err(|e| e.to_string())?;
            store.add_bell(8).map_err(|e| e.to_string())?;
        }
        let mut d = Data {
            store,
            assets,
            plans: Vec::new(),
            plan: None,
            all_plans: Vec::new(),
            done: Vec::new(),
            library: Vec::new(),
            equipment: Vec::new(),
            routines: Vec::new(),
            stages: Vec::new(),
            workouts: Vec::new(),
            history: Vec::new(),
            run_sets: Default::default(),
        };
        d.refresh();
        Ok(d)
    }

    /// Reloads every cached list from the store.
    pub fn refresh(&mut self) {
        self.plans = self.store.plans().unwrap_or_default();
        self.plan = self.store.active_plan().ok().flatten();
        self.all_plans = self.plans.iter().filter_map(|p| self.store.plan(&p.id).ok()).collect();
        self.done = self.plan.as_ref().and_then(|p| self.store.done_sessions(&p.id).ok()).unwrap_or_default();
        self.library = self.store.library().unwrap_or_default();
        self.equipment = self.store.equipment().unwrap_or_default();
        self.routines = self.store.routines().unwrap_or_default();
        self.stages = self.store.stages().unwrap_or_default();
        self.workouts = self.store.workouts().unwrap_or_default();
        self.history = self.store.history().unwrap_or_default();
        self.run_sets = self.store.all_sets().unwrap_or_default();
    }

    /// An exercise's sets in each finished run, newest first, from the loaded history.
    pub fn exercise_runs(&self, id: &str) -> Vec<dekiru_store::ExerciseRun> {
        self.history
            .iter()
            .filter_map(|r| {
                let sets: Vec<_> = self.run_sets.get(&r.id)?.iter().filter(|s| s.exercise == id).cloned().collect();
                (!sets.is_empty()).then(|| dekiru_store::ExerciseRun { run: r.id.clone(), name: r.name.clone(), started: r.started, sets })
            })
            .collect()
    }

    pub fn stage(&self, id: Option<&str>) -> Option<&dekiru_core::model::Stage> {
        self.stages.iter().find(|s| Some(s.id.as_str()) == id)
    }

    /// Where a stage falls in the cycle, for sorting; no stage sorts last.
    pub fn stage_pos(&self, id: Option<&str>) -> usize {
        self.stages.iter().position(|s| Some(s.id.as_str()) == id).unwrap_or(usize::MAX)
    }

    pub fn exercise(&self, id: &str) -> Option<&Exercise> {
        self.library.iter().map(|e| &e.exercise).find(|e| e.id == id)
    }

    pub fn exercise_name(&self, id: &str) -> String {
        self.exercise(id).map_or_else(|| id.to_string(), |e| e.name.clone())
    }

    /// A workout with its shared routines filled in, as it plays.
    pub fn resolve(&self, w: &Workout) -> Workout {
        w.resolved(&self.routines)
    }

    pub fn equipment_name(&self, id: Option<&str>) -> String {
        match id {
            None => "No equipment".into(),
            Some(id) => self.equipment.iter().find(|q| q.id == id).map_or_else(|| id.to_string(), |q| q.name.clone()),
        }
    }

    pub fn video_path(&self, file: &str) -> PathBuf {
        self.assets.join("videos").join(file)
    }

    pub fn sound_path(&self, file: &str) -> PathBuf {
        self.assets.join("sounds").join(file)
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// "24 Dec 2026, 07:36" in local time is more than std offers; UTC date is enough for a list.
pub fn date_text(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let (y, m, d) = civil_from_days(days);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn mmss(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
