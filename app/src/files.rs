//! JSON import and export through the system file dialogs.

use crate::State;
use crate::data::now_ms;
use dekiru_core::model::Plan;
use dekiru_store::{Backup, History};
use rune::{FileDialogOptions, Tx};

fn json_filter() -> Vec<(String, Vec<String>)> {
    vec![("JSON".into(), vec!["json".into()])]
}

fn save_as(tx: &mut Tx, title: &str, file_name: String, json: String) {
    let opts = FileDialogOptions { title: title.into(), file_name: Some(file_name), filters: json_filter(), ..Default::default() };
    tx.pick_save_file(opts, move |s: &mut State, res, _| match res {
        Ok(Some(handle)) => match handle.write_bytes(json.as_bytes()) {
            Ok(()) => s.toast(format!("Saved {}", handle.name())),
            Err(e) => s.toast(format!("Could not save: {e}")),
        },
        Ok(None) => {}
        Err(e) => s.toast(format!("Could not save: {e:?}")),
    });
}

pub fn export_plan(s: &mut State, tx: &mut Tx, id: &str) {
    match s.data.store.plan(id).map_err(|e| e.to_string()).and_then(|p| serde_json::to_string_pretty(&p).map_err(|e| e.to_string())) {
        Ok(json) => save_as(tx, "Export plan", format!("{id}.kbplan.json"), json),
        Err(e) => s.toast(e),
    }
}

pub fn export_history(s: &mut State, tx: &mut Tx) {
    match s.data.store.export_history(now_ms()).map_err(|e| e.to_string()).and_then(|h| serde_json::to_string_pretty(&h).map_err(|e| e.to_string())) {
        Ok(json) => save_as(tx, "Export history", "dekiru-history.json".into(), json),
        Err(e) => s.toast(e),
    }
}

pub fn export_backup(s: &mut State, tx: &mut Tx) {
    match s.data.store.export_backup(now_ms()).map_err(|e| e.to_string()).and_then(|b| serde_json::to_string_pretty(&b).map_err(|e| e.to_string())) {
        Ok(json) => save_as(tx, "Export backup", "dekiru-backup.json".into(), json),
        Err(e) => s.toast(e),
    }
}

/// Imports any of the three formats, told apart by their `format` field.
pub fn import(_: &mut State, tx: &mut Tx) {
    let opts = FileDialogOptions { title: "Import JSON".into(), filters: json_filter(), ..Default::default() };
    tx.pick_file(opts, |s: &mut State, res, _| {
        let handle = match res {
            Ok(Some(h)) => h,
            Ok(None) => return,
            Err(e) => return s.toast(format!("Could not open: {e:?}")),
        };
        let msg = handle.read_bytes().map_err(|e| e.to_string()).and_then(|bytes| import_bytes(s, &bytes));
        s.data.refresh();
        s.toast(msg.unwrap_or_else(|e| format!("Import failed: {e}")));
    });
}

pub fn import_bytes(s: &mut State, bytes: &[u8]) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let format = value.get("format").and_then(|f| f.as_str()).unwrap_or_default().to_string();
    match format.as_str() {
        dekiru_core::model::PLAN_FORMAT => {
            let plan: Plan = serde_json::from_value(value).map_err(|e| e.to_string())?;
            // A new version of a plan already here: finished and skipped sessions keep their
            // weeks and days.
            match s.data.store.plan(&plan.id) {
                Ok(old) => {
                    let map = dekiru_core::model::renumbering(&old, &plan, Some);
                    s.data.store.save_plan_remapped(&plan, |n| map.iter().find(|(o, _)| *o == n).and_then(|(_, to)| *to)).map_err(|e| e.to_string())?;
                }
                Err(_) => s.data.store.import_plan(&plan).map_err(|e| e.to_string())?,
            }
            s.undo = None;
            Ok(format!("Imported plan \"{}\" ({} sessions)", plan.name, plan.sessions().len()))
        }
        dekiru_store::HISTORY_FORMAT => {
            let h: History = serde_json::from_value(value).map_err(|e| e.to_string())?;
            let n = s.data.store.import_history(&h).map_err(|e| e.to_string())?;
            Ok(format!("Imported {n} workout(s); {} already here", h.runs.len() - n))
        }
        dekiru_store::BACKUP_FORMAT => {
            let b: Backup = serde_json::from_value(value).map_err(|e| e.to_string())?;
            let n = s.data.store.import_backup(&b).map_err(|e| e.to_string())?;
            Ok(format!("Restored backup: {} plan(s), {n} new workout(s)", b.plans.len()))
        }
        "" => Err("not a Dekiru file (no \"format\" field)".into()),
        other => Err(format!("unsupported format \"{other}\"")),
    }
}
