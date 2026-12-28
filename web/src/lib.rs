//! [`analyze`](sentence_roles::analyze) as a WebAssembly module without
//! imports, for a web page.
//!
//! The page and the module share one buffer. The page asks for its room with
//! [`reserve`] and writes the tokens of a sentence there, as UTF-8 with a NUL
//! between two tokens. [`analyze`] replaces them by the roles, as JSON with a
//! NUL at its end. `docs/WEB.md` shows the calls and the JSON.

use std::cell::RefCell;
use std::sync::LazyLock;

use sentence_roles::{Role, RoleGroup, jieba_rs::Jieba};

static JIEBA: LazyLock<Jieba> = LazyLock::new(Jieba::new);

thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Makes room for a sentence of so many bytes, and returns its address.
#[expect(unsafe_code, reason = "the page calls it by its name")]
#[unsafe(no_mangle)]
pub extern "C" fn reserve(bytes: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|buffer| {
        buffer.clear();
        buffer.resize(bytes, 0);
        buffer.as_mut_ptr()
    })
}

/// Analyzes the sentence in the buffer, and returns the address of the JSON.
/// The first call reads jieba's dictionary, which takes a moment.
///
/// # Panics
///
/// If the sentence is not UTF-8.
#[expect(unsafe_code, reason = "the page calls it by its name")]
#[unsafe(no_mangle)]
pub extern "C" fn analyze() -> *const u8 {
    BUFFER.with_borrow_mut(|buffer| {
        let sentence = str::from_utf8(buffer).expect("the sentence is UTF-8");
        *buffer = answer(sentence).into_bytes();
        buffer.push(0);
        buffer.as_ptr()
    })
}

fn answer(sentence: &str) -> String {
    let tokens: Vec<&str> = sentence.split('\0').collect();
    let analysis = sentence_roles::analyze(&tokens, &JIEBA);
    format!(
        r#"{{"roles":{},"phrases":{}}}"#,
        json(&analysis.roles),
        json(&analysis.phrases)
    )
}

fn json(groups: &[RoleGroup]) -> String {
    let groups: Vec<String> = groups
        .iter()
        .map(|RoleGroup { role, tokens }| {
            format!(
                r#"{{"role":"{}","start":{},"end":{}}}"#,
                name(*role),
                tokens.start,
                tokens.end
            )
        })
        .collect();
    format!("[{}]", groups.join(","))
}

fn name(role: Role) -> &'static str {
    match role {
        Role::Subject => "subject",
        Role::Predicate => "predicate",
        Role::Object => "object",
        Role::Attributive => "attributive",
        Role::Adverbial => "adverbial",
        Role::Complement => "complement",
        Role::Pivot => "pivot",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_has_the_roles_and_the_phrases_over_them() {
        assert_eq!(
            answer("我\0喜欢\0看\0书\0。"),
            concat!(
                r#"{"roles":[{"role":"subject","start":0,"end":1},"#,
                r#"{"role":"predicate","start":1,"end":2},"#,
                r#"{"role":"predicate","start":2,"end":3},"#,
                r#"{"role":"object","start":3,"end":4}],"#,
                r#""phrases":[{"role":"object","start":2,"end":4}]}"#
            )
        );
    }

    #[test]
    fn a_sentence_without_roles_has_empty_lists() {
        assert_eq!(answer("禁止停车"), r#"{"roles":[],"phrases":[]}"#);
        assert_eq!(answer(""), r#"{"roles":[],"phrases":[]}"#);
    }

    #[test]
    fn the_buffer_takes_the_sentence_and_then_holds_the_answer() {
        assert!(!reserve(6).is_null());
        BUFFER.with_borrow_mut(|buffer| buffer.copy_from_slice("你好".as_bytes()));
        assert!(!analyze().is_null());
        BUFFER.with_borrow(|buffer| {
            assert_eq!(buffer.strip_suffix(&[0]), Some(answer("你好").as_bytes()));
        });
    }
}
