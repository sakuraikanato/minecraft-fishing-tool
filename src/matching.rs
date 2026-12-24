use crate::ocr::normalize;
use minecraft_fishing_tool::{
    fishing::{BITE, BREAK, CAST, REEL},
    subtitle::DEFAULTS,
};
use regex::{Regex, RegexBuilder};

pub const NAMES: [&str; 4] = ["投げ", "食いつき", "回収", "破損"];
pub const LIMIT: usize = 128;

enum Rule {
    Contains(String),
    Expression(Regex),
}

impl Rule {
    fn matches(&self, text: &str) -> bool {
        match self {
            Self::Contains(needle) => text.contains(needle),
            // A zero-width boundary must not trigger input by itself.
            Self::Expression(re) => re.find_iter(text).any(|m| !m.is_empty()),
        }
    }
}

pub struct Rules {
    bite: Rule,
}

impl Rules {
    pub fn compile(raw: &str, use_regex: bool) -> Result<Self, String> {
        if raw.encode_utf16().count() > LIMIT || raw.contains(['\n', '\r', '\0']) {
            return Err(format!(
                "食いつきの字幕は{LIMIT}文字以内の1行で指定してください。"
            ));
        }
        // Only literal searches use the same normalization as the OCR text.
        let source = if use_regex {
            raw.to_owned()
        } else {
            normalize(raw)
        };
        if source.trim().is_empty() {
            return Err(format!(
                "食いつきの字幕を入力してください。標準は「{}」です。",
                DEFAULTS[BITE]
            ));
        }
        let bite = if use_regex {
            let re = RegexBuilder::new(&source)
                .size_limit(2 * 1024 * 1024)
                .build()
                .map_err(|e| {
                    format!(
                        "食いつきの正規表現が無効です。 {}",
                        e.to_string().lines().last().unwrap_or("")
                    )
                })?;
            if re.is_match("") {
                return Err("食いつきに空文字にも一致する正規表現は使えません。".into());
            }
            Rule::Expression(re)
        } else {
            Rule::Contains(source)
        };
        Ok(Self { bite })
    }

    /// Automatic events take precedence within a line, even for a broad bite regex.
    pub fn check(&self, normalized: &str) -> [bool; 4] {
        let mut hits = [false; 4];
        for i in [CAST, REEL, BREAK] {
            hits[i] = normalized.contains(DEFAULTS[i]);
        }
        hits[BITE] = !hits.contains(&true) && self.bite.matches(normalized);
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_is_partial_and_metacharacters_stay_literal() {
        let rules = Rules::compile("　沈 む ", false).unwrap();
        assert_eq!(
            rules.check("遠くで浮きが沈む音"),
            [false, true, false, false]
        );
        let rules = Rules::compile("沈.", false).unwrap();
        assert!(!rules.check("浮きが沈む")[BITE]);
        assert!(rules.check("沈.")[BITE]);
    }

    #[test]
    fn regex_is_opt_in_preserves_syntax_and_matches_japanese() {
        let rules = Rules::compile(r"^浮き.{0,2}(沈む|跳ねる)\d*$", true).unwrap();
        assert!(rules.check(DEFAULTS[BITE])[BITE]);
        assert!(rules.check(&normalize("＜ 浮き が跳ねる１２３ ＞"))[BITE]);
        assert!(!rules.check("遠くで浮きが跳ねる音")[BITE]);
        assert!(!rules.check("浮きが")[BITE]);
        assert!(!rules.check("沈む")[BITE]);
    }

    #[test]
    fn automatic_events_cannot_become_bites() {
        let rules = Rules::compile(".+", true).unwrap();
        for (i, label) in DEFAULTS.iter().enumerate() {
            assert_eq!(rules.check(label), std::array::from_fn(|j| j == i));
        }
        assert_eq!(
            rules.check(&normalize(" ＜ 浮き が回収される ＞ ")),
            [false, false, true, false]
        );
        assert_eq!(
            rules.check("アイテムが壊れる音"),
            [false, false, false, true]
        );
        assert_eq!(
            Rules::compile("浮き", false).unwrap().check(DEFAULTS[CAST]),
            [true, false, false, false]
        );
    }

    #[test]
    fn invalid_or_empty_patterns_never_trigger() {
        for expr in ["", "(", r"[", r".*", r"沈む|", r"(?=投げ)"] {
            let error = Rules::compile(expr, true).err().unwrap();
            assert!(error.contains("食いつき"));
        }
        let rules = Rules::compile(r"\b", true).unwrap();
        assert!(!rules.check("浮きが沈む")[BITE]);
        for text in ["", "＜ ＞", "沈む\n投げ", &"浮".repeat(LIMIT + 1)] {
            assert!(Rules::compile(text, false).is_err());
        }
    }
}
