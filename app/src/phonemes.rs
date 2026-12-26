//! Text to phonemes for Piper voices, from a pronunciation dictionary.
//!
//! sherpa-onnx 2.0 dropped the espeak phonemizer Piper was built around, so the phonemes are
//! looked up here instead, in Kokoro's ready-made US or GB English dictionary. Kokoro writes a
//! few sounds in its own shorthand ("O" for the vowel in "go"); those are swapped for the IPA
//! that Piper's espeak-trained voices expect. Nothing else about a word's sound is changed.
#![cfg_attr(not(feature = "voice"), allow(unused_imports, dead_code))]

use std::collections::HashMap;
use std::path::Path;

/// Kokoro (misaki) shorthand → espeak IPA. Every other symbol is the same in both.
const SWAPS: &[(&str, &str)] = &[
    ("A", "eɪ"),
    ("I", "aɪ"),
    ("W", "aʊ"),
    ("Y", "ɔɪ"),
    ("O", "oʊ"),
    ("Q", "əʊ"),
    ("ʤ", "dʒ"),
    ("ʧ", "tʃ"),
    ("ᵊ", "ə"),
    ("T", "ɾ"),
    // espeak marks long vowels; Kokoro leaves them implied.
    ("i", "iː"),
    ("u", "uː"),
    ("ɑ", "ɑː"),
    ("ɔ", "ɔː"),
    ("ɜ", "ɜː"),
];

pub struct Lexicon {
    words: HashMap<String, String>,
}

impl Lexicon {
    /// Reads a Kokoro dictionary ("word p h o n e s" per line), keeping only words whose every
    /// sound the voice knows (`tokens`: the voice's tokens.txt).
    pub fn load(lexicon: &Path, tokens: &Path) -> Result<Lexicon, String> {
        let known: std::collections::HashSet<char> = std::fs::read_to_string(tokens)
            .map_err(|e| format!("{}: {e}", tokens.display()))?
            .lines()
            .filter_map(|l| l.rsplit_once(' ').and_then(|(t, _)| t.chars().next()))
            .collect();
        let text = std::fs::read_to_string(lexicon).map_err(|e| format!("{}: {e}", lexicon.display()))?;
        Ok(Lexicon::parse(&text, |c| known.contains(&c)))
    }

    fn parse(text: &str, known: impl Fn(char) -> bool) -> Lexicon {
        let mut words = HashMap::with_capacity(200_000);
        for line in text.lines() {
            let mut it = line.split_whitespace();
            let Some(word) = it.next() else { continue };
            let mut ipa = String::new();
            for p in it {
                ipa.push_str(SWAPS.iter().find(|(k, _)| *k == p).map_or(p, |(_, v)| v));
            }
            if !ipa.is_empty() && ipa.chars().all(&known) {
                words.insert(word.to_lowercase(), ipa);
            }
        }
        Lexicon { words }
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    /// The word, or its plural or possessive when only the stem is listed ("squats", "rest's").
    fn lookup(&self, w: &str) -> Option<String> {
        if let Some(p) = self.words.get(w) {
            return Some(p.clone());
        }
        for (end, add) in [("'s", "z"), ("s", "z"), ("ing", "ɪŋ")] {
            if let Some(stem) = w.strip_suffix(end)
                && let Some(p) = self.words.get(stem)
            {
                return Some(format!("{p}{add}"));
            }
        }
        // "-ed" sounds as the stem ends: "loaded" (ɪd), "jumped" (t), "played" (d).
        if let Some(stem) = w.strip_suffix("ed")
            && let Some(p) = self.words.get(stem).or_else(|| self.words.get(&format!("{stem}e")))
        {
            let last = p.chars().rev().find(|c| c.is_alphabetic()).unwrap_or('d');
            let add = match last {
                't' | 'd' | 'ɾ' => "ɪd",
                'p' | 'k' | 'f' | 's' | 'ʃ' | 'θ' => "t",
                _ => "d",
            };
            return Some(format!("{p}{add}"));
        }
        None
    }

    /// A word the dictionary lacks, read as known words run together: "deadlift" as "dead lift",
    /// "bodyweight", "unloaded". The split keeping both halves longest wins; at most three parts.
    fn compound(&self, w: &str, parts: usize) -> Option<String> {
        if parts < 2 || w.chars().count() < 4 {
            return None;
        }
        let mut best: Option<(usize, String)> = None;
        for (i, _) in w.char_indices().skip(2) {
            let (a, b) = w.split_at(i);
            if b.chars().count() < 2 {
                break;
            }
            // "un-" is a prefix, not a word the dictionary lists.
            let Some(pa) = self.lookup(a).or_else(|| (a == "un").then(|| "ˌʌn".to_string())) else { continue };
            let Some(pb) = self.lookup(b).or_else(|| self.compound(b, parts - 1)) else { continue };
            let score = a.chars().count().min(b.chars().count());
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, format!("{pa}{pb}")));
            }
        }
        best.map(|(_, p)| p)
    }

    /// Appends a word's phonemes. Returns false when it had to be spelled out.
    fn word(&self, w: &str, out: &mut String) -> bool {
        if let Some(p) = self.lookup(w).or_else(|| self.compound(w, 3)) {
            out.push_str(&p);
            return true;
        }
        // Nothing fits (an abbreviation, most likely): spell it, so it is at least heard.
        let mut first = true;
        for c in w.chars().filter(char::is_ascii_alphanumeric) {
            if let Some(p) = self.words.get(&c.to_string()) {
                if !first {
                    out.push(' ');
                }
                out.push_str(p);
                first = false;
            }
        }
        false
    }

    /// The words in `text` that would be spelled out letter by letter.
    pub fn spelled(&self, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        for raw in text.split_whitespace() {
            let lower = raw.to_lowercase().replace('’', "'");
            let core = lower.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
            for part in core.split(['-', '–', '—']).filter(|p| !p.is_empty()) {
                if !self.word(part, &mut String::new()) {
                    out.push(part.to_string());
                }
            }
        }
        out
    }

    /// Text → one phoneme string per sentence, as Unicode codepoints for sherpa-onnx. Numbers
    /// should already be words.
    pub fn phonemes(&self, text: &str) -> Vec<Vec<i32>> {
        let mut sentences = Vec::new();
        let mut cur = String::new();
        for raw in text.split_whitespace() {
            // A curly apostrophe ("world’s") is the same as a straight one.
            let lower = raw.to_lowercase().replace('’', "'");
            let core = lower.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
            for (i, part) in core.split(['-', '–', '—']).filter(|p| !p.is_empty()).enumerate() {
                if i > 0 || !cur.is_empty() && !cur.ends_with(' ') {
                    cur.push(' ');
                }
                self.word(part, &mut cur);
            }
            let tail: String = raw.chars().rev().take_while(|c| ".,?!;:".contains(*c)).collect::<Vec<_>>().into_iter().rev().collect();
            if !tail.is_empty() {
                // A "," or ";" in the middle is a pause; ".", "?" and "!" end the sentence.
                cur.push_str(&tail.replace([';', ':'], ","));
                if tail.contains(['.', '?', '!']) {
                    sentences.push(cur.trim().chars().map(|c| c as i32).collect());
                    cur.clear();
                    continue;
                }
            }
            cur.push(' ');
        }
        if !cur.trim().is_empty() {
            sentences.push(cur.trim().chars().map(|c| c as i32).collect());
        }
        sentences
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex() -> Lexicon {
        Lexicon::parse(
            "go ɡ ˈ O\nrest ɹ ˈ ɛ s t\nset s ˈ ɛ t\nb b ˈ i\nk k ˈ A\ndead d ˈ ɛ d\nlift l ˈ ɪ f t\nbody b ˈ ɑ d i\nweight w ˈ A t\nworld w ˈ ɜ l d\n",
            |_| true,
        )
    }

    #[test]
    fn looks_up_swaps_and_splits_sentences() {
        let l = lex();
        let s: Vec<String> = l.phonemes("Go. Rest's set!").iter().map(|v| v.iter().map(|&c| char::from_u32(c as u32).unwrap()).collect()).collect();
        assert_eq!(s, vec!["ɡˈoʊ.", "ɹˈɛstz sˈɛt!"]);
    }

    fn say(l: &Lexicon, text: &str) -> String {
        l.phonemes(text).concat().iter().map(|&c| char::from_u32(c as u32).unwrap()).collect()
    }

    #[test]
    fn reads_run_together_words_as_their_parts() {
        let l = lex();
        assert_eq!(say(&l, "deadlift"), "dˈɛdlˈɪft");
        assert_eq!(say(&l, "Bodyweight deadlifts"), "bˈɑːdiːwˈeɪt dˈɛdlˈɪftz");
        assert_eq!(say(&l, "World’s"), "wˈɜːldz", "a curly apostrophe is an apostrophe");
        assert_eq!(l.spelled("deadlift bodyweight kb"), ["kb"]);
        assert_eq!(say(&l, "lifted"), "lˈɪftɪd", "-ed after a t");
        assert_eq!(say(&l, "go–set"), "ɡˈoʊ sˈɛt", "an en dash splits words like a hyphen");
    }

    #[test]
    fn spells_unknown_words_and_drops_unvoiceable_ones() {
        let l = lex();
        let s: String = l.phonemes("kb").concat().iter().map(|&c| char::from_u32(c as u32).unwrap()).collect();
        assert_eq!(s, "kˈeɪ bˈiː");
        let only_ascii = Lexicon::parse("go ɡ ˈ O\nset s ˈ ɛ t\n", |c| c.is_ascii());
        assert_eq!(only_ascii.len(), 0, "a word with any sound the voice lacks is left out");
    }

    /// Needs the models: `DEKIRU_MODELS` with a Piper voice and both dictionaries. Lists any word in
    /// the exercise library that would be spelled out rather than said.
    #[test]
    #[ignore]
    fn every_exercise_is_said_not_spelled() {
        let dir = std::path::PathBuf::from(std::env::var("DEKIRU_MODELS").expect("DEKIRU_MODELS"));
        let lib: serde_json::Value = serde_json::from_str(include_str!("../../assets/library/exercises.json")).unwrap();
        let text: Vec<String> = lib["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|e| [e["name"].as_str().unwrap_or("").to_string(), e["cue"].as_str().unwrap_or("").to_string()])
            .map(|t| dekiru_core::voice::numbers_in_words(&t))
            .collect();
        for (lexicon, voice) in [("lexicon-us-en.txt", "en_US-amy-medium"), ("lexicon-gb-en.txt", "en_GB-alan-medium")] {
            let l = Lexicon::load(&dir.join(lexicon), &dir.join(format!("vits-piper-{voice}/tokens.txt"))).expect("lexicon");
            let mut spelled: Vec<String> = text.iter().flat_map(|t| l.spelled(t)).collect();
            spelled.sort();
            spelled.dedup();
            assert!(spelled.is_empty(), "{lexicon} spells out: {spelled:?}");
        }
    }
}
