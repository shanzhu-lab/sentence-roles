//! Which part each word of a Chinese sentence plays in its clause
//! (句子成分), and which characters are a measure word (量词), by rules over
//! word classes, with no language model.
//!
//! [`analyze`] is a function of the tokens alone. A word's class comes from
//! the lexicon (`roles.lexicon`), else from jieba's dictionary tag. The rules
//! then read each clause from left to right. A clause they do not settle is
//! left without roles, and [`GaveUp`] says why: a wrong mark teaches a
//! mistake, a missing one costs nothing. `docs/RULES.md` describes the rules.
//!
//! ```
//! use sentence_roles::{Role, analyze, jieba_rs::Jieba};
//!
//! let jieba = Jieba::new();
//! let tokens = ["我", "买", "了", "一本", "书", "。"];
//! let analysis = analyze(&tokens, &jieba);
//!
//! let roles: Vec<(Role, &str)> = analysis
//!     .roles
//!     .iter()
//!     .map(|group| (group.role, tokens[group.tokens.start]))
//!     .collect();
//! assert_eq!(
//!     roles,
//!     [
//!         (Role::Subject, "我"),
//!         (Role::Predicate, "买"),
//!         (Role::Attributive, "一本"),
//!         (Role::Object, "书"),
//!     ]
//! );
//! assert_eq!(analysis.measures[3], Some(1..2), "the 本 of 一本");
//! ```

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

pub use jieba_rs;
use jieba_rs::Jieba;

/// The part a word plays in its clause (句子成分), as Chinese school
/// grammar has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// 主语: the head of the noun phrase the clause is about.
    Subject,
    /// 谓语: the verb or adjective that says something of it.
    Predicate,
    /// 宾语: the head of the noun phrase after the verb.
    Object,
    /// 定语: what modifies a noun.
    Attributive,
    /// 状语: what modifies a verb.
    Adverbial,
    /// 补语: what follows the verb about its result or degree.
    Complement,
    /// 兼语: the object of one verb that is the subject of the next
    /// (老师让**我们**写汉字).
    Pivot,
}

/// A run of tokens of a sentence that play one role together: a head
/// word, the words of one modifier, or a phrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleGroup {
    pub role: Role,
    /// Indices into the tokens.
    pub tokens: Range<usize>,
}

/// What the analysis says of one sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    /// In order, never overlapping; indices into the tokens.
    pub roles: Vec<RoleGroup>,
    /// The phrases that play a role as a whole: a verb or a clause as
    /// object. In order, never overlapping.
    pub phrases: Vec<RoleGroup>,
    /// Per token, its characters that are a measure word.
    pub measures: Vec<Option<Range<usize>>>,
    /// Per clause that has words: marked, or why not.
    pub clauses: Vec<Result<(), GaveUp>>,
}

/// Why a clause is left without roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GaveUp {
    /// A word of no known class, or one of two classes its neighbors do
    /// not tell apart.
    UnknownWord,
    /// No verb or adjective where a predicate can stand.
    NoPredicate,
    /// One adjective alone (好，…): a reply, not a clause.
    OneWord,
    /// Words are left after the predicate and its object.
    LeftOver,
    /// Two noun phrases before the predicate (这本书我看过).
    Topic,
    /// A verb right after a verb that is none of motion.
    TwoVerbs,
    /// A verb or a clause as the object of a verb that the rules do not
    /// settle (我觉得好), or one inside another.
    VerbObject,
    /// A pivotal verb without its pivot before the next verb (请坐).
    Pivotal,
    /// One verb twice in a clause (看书看了很久, 看了看).
    VerbCopied,
    /// A verb before 的 (我买的书).
    RelativeClause,
    /// 的 with no noun after it (这是我的).
    DeWithoutNoun,
    /// A prepositional phrase after the verb other than 在, 到 and 给
    /// before a place or a person (走向门口, 玩到很晚).
    PrepositionAfterVerb,
    /// Two noun phrases after a verb that takes one (买学生书), or after
    /// one that takes two where the first could hold the second.
    DoubleObject,
    /// A clause that is no sentence of its own (我买书的时候).
    Subordinate,
    /// A complement the rules cannot tell from something else.
    Complement,
    /// A time or a place before the verb and no other subject: when or
    /// where (明天来, 路上堵车), or what the clause is about (春天来了)? Or a
    /// time that may belong to the noun after it (昨天那个人).
    Setting,
    /// A noun that reads as a verb with its object (放风筝, 戴眼镜) where a
    /// verb may stand as well: after a verb of motion, a modal or pivotal
    /// verb, or a complement.
    VerbOrNoun,
}

/// The roles and measure words of a sentence's tokens, punctuation
/// included. The tags of the words come from `jieba` with its built-in
/// dictionary, which the lexicon and the rules are written against. Nothing
/// is segmented: the tokens may come from jieba or from elsewhere.
pub fn analyze(tokens: &[&str], jieba: &Jieba) -> Analysis {
    let lexicon = &*LEXICON;
    let mut words: Vec<Word<'_>> = tokens
        .iter()
        .map(|token| lexicon.word(token, jieba))
        .collect();
    settle(&mut words, lexicon);
    let mut marks = Vec::new();
    let mut clauses = Vec::new();
    for clause in clause_ranges(&words) {
        let parser = Parser {
            words: &words[clause.clone()],
            lexicon,
            nested: false,
            cut: words
                .get(clause.end)
                .is_some_and(|word| word.class == Class::ClauseConjunction),
            leads: words.get(clause.end).is_some_and(|word| word.text == "，"),
        };
        let said: String = parser.words.iter().map(|word| word.text).collect();
        let phrase = lexicon.classes.get(said.as_str()) == Some(&Class::Phrase);
        if phrase || !parser.words.iter().any(|word| word.class.is_content()) {
            continue;
        }
        let parsed = parser.parse().map(|found| {
            marks.extend(found.into_iter().map(|mark| Mark {
                at: clause.start + mark.at.start..clause.start + mark.at.end,
                ..mark
            }));
        });
        clauses.push(parsed);
    }
    let (phrases, marks): (Vec<Mark>, Vec<Mark>) = marks
        .into_iter()
        .partition(|mark| mark.kind == Kind::Phrase);
    let phrases = phrases.into_iter().map(|mark| RoleGroup {
        role: mark.role,
        tokens: mark.at,
    });
    Analysis {
        roles: groups(marks),
        phrases: phrases.collect(),
        measures: words.into_iter().map(|word| word.measure).collect(),
        clauses,
    }
}

/// The class of a word, as far as the rules tell classes apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Noun,
    Pronoun,
    /// 这, 那, 什么: before a noun, or alone in its place.
    Determiner,
    Numeral,
    /// A measure word after a numeral or a demonstrative.
    Measure,
    /// A numeral or demonstrative with its measure word, as one token.
    Quantity(Counts),
    /// 一点儿, 一些.
    Amount,
    Time,
    Localizer,
    Verb,
    Adjective,
    /// A verb or a noun (jieba's `vn`, `an`), until its neighbors say.
    VerbNoun,
    /// An adjective, or an adverb before a verb (多, 快; jieba's `ad`).
    AdjectiveAdverb,
    Preposition,
    Adverb,
    Modal,
    Aspect,
    De,
    Di,
    Dei,
    Final,
    ClauseConjunction,
    WordConjunction,
    /// Said alone (谢谢); an interjection.
    Phrase,
    /// 、
    List,
    /// Punctuation: a clause ends here.
    Break,
    Unknown,
}

impl Class {
    /// Whether a clause of such words alone is worth counting.
    fn is_content(self) -> bool {
        !matches!(
            self,
            Self::Break
                | Self::List
                | Self::Phrase
                | Self::Final
                | Self::Aspect
                | Self::ClauseConjunction
        )
    }
}

/// What a numeral with its measure word counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counts {
    /// 一本, 这个.
    Things,
    /// 三次.
    Times,
    /// 一年.
    Duration,
    /// 七点.
    Clock,
}

/// What the lexicon says of a word beside its class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Property {
    Measure,
    Degree,
    Prefix,
    Complement,
    TakesVerb,
    Pivotal,
    Motion,
    PrepositionVerb,
    Close,
    Verbal,
    Duration,
    DurationNoun,
    Clock,
    Subordinator,
    Exists,
    MeasureNoun,
    Directed,
    DoubleObject,
    Resulting,
    ModalVerb,
    TakesTime,
    TakesClause,
    Opinion,
    Watched,
    Means,
    Surname,
    Title,
    Opener,
    Aside,
    Joined,
    Unit,
}

enum Section {
    Class(Class),
    Property(Property),
}

impl Section {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "pronoun" => Self::Class(Class::Pronoun),
            "determiner" => Self::Class(Class::Determiner),
            "numeral" => Self::Class(Class::Numeral),
            "amount" => Self::Class(Class::Amount),
            "localizer" | "plural" => Self::Class(Class::Localizer),
            "preposition" => Self::Class(Class::Preposition),
            "adverb" => Self::Class(Class::Adverb),
            "adjective-adverb" => Self::Class(Class::AdjectiveAdverb),
            "modal" => Self::Class(Class::Modal),
            "aspect" => Self::Class(Class::Aspect),
            "de" => Self::Class(Class::De),
            "di" => Self::Class(Class::Di),
            "dei" => Self::Class(Class::Dei),
            "unsure" => Self::Class(Class::Unknown),
            "final" => Self::Class(Class::Final),
            "clause-conjunction" => Self::Class(Class::ClauseConjunction),
            "word-conjunction" => Self::Class(Class::WordConjunction),
            "phrase" => Self::Class(Class::Phrase),
            "time" => Self::Class(Class::Time),
            "verb" => Self::Class(Class::Verb),
            "verb-noun" => Self::Class(Class::VerbNoun),
            "adjective" => Self::Class(Class::Adjective),
            "noun" => Self::Class(Class::Noun),
            "measure" => Self::Property(Property::Measure),
            "degree" => Self::Property(Property::Degree),
            "prefix" => Self::Property(Property::Prefix),
            "complement" => Self::Property(Property::Complement),
            "takes-verb" => Self::Property(Property::TakesVerb),
            "pivotal" => Self::Property(Property::Pivotal),
            "motion" => Self::Property(Property::Motion),
            "preposition-verb" => Self::Property(Property::PrepositionVerb),
            "close" => Self::Property(Property::Close),
            "verbal" => Self::Property(Property::Verbal),
            "duration" => Self::Property(Property::Duration),
            "duration-noun" => Self::Property(Property::DurationNoun),
            "clock" => Self::Property(Property::Clock),
            "subordinator" => Self::Property(Property::Subordinator),
            "exists" => Self::Property(Property::Exists),
            "measure-noun" => Self::Property(Property::MeasureNoun),
            "directed" => Self::Property(Property::Directed),
            "double-object" => Self::Property(Property::DoubleObject),
            "resulting" => Self::Property(Property::Resulting),
            "modal-verb" => Self::Property(Property::ModalVerb),
            "takes-time" => Self::Property(Property::TakesTime),
            "takes-clause" => Self::Property(Property::TakesClause),
            "opinion" => Self::Property(Property::Opinion),
            "watched" => Self::Property(Property::Watched),
            "opener" => Self::Property(Property::Opener),
            "means" => Self::Property(Property::Means),
            "surname" => Self::Property(Property::Surname),
            "title" => Self::Property(Property::Title),
            "aside" => Self::Property(Property::Aside),
            "joined" => Self::Property(Property::Joined),
            "unit" => Self::Property(Property::Unit),
            _ => return None,
        })
    }
}

static LEXICON: LazyLock<Lexicon> = LazyLock::new(|| Lexicon::read(include_str!("roles.lexicon")));

/// The closed word classes, and what else the rules need to know of
/// single words.
struct Lexicon {
    classes: HashMap<&'static str, Class>,
    /// Per word, a bit for each [`Property`] it has.
    properties: HashMap<&'static str, u32>,
    /// Longest first.
    prefixes: Vec<&'static str>,
    /// The words with [`Property::Joined`].
    joined: Vec<&'static str>,
}

impl Lexicon {
    /// A section it does not know is skipped; a test keeps the file free
    /// of them.
    fn read(source: &'static str) -> Self {
        let mut lexicon = Self {
            classes: HashMap::new(),
            properties: HashMap::new(),
            prefixes: Vec::new(),
            joined: Vec::new(),
        };
        for (section, word) in entries(source) {
            match Section::named(section) {
                Some(Section::Class(class)) => {
                    lexicon.classes.insert(word, class);
                }
                Some(Section::Property(property)) => {
                    *lexicon.properties.entry(word).or_default() |= 1 << property as u32;
                    if property == Property::Prefix {
                        lexicon.prefixes.push(word);
                    }
                    if property == Property::Joined {
                        lexicon.joined.push(word);
                    }
                }
                None => {}
            }
        }
        lexicon
            .prefixes
            .sort_by_key(|prefix| std::cmp::Reverse(prefix.len()));
        lexicon
    }

    fn has(&self, word: &str, property: Property) -> bool {
        self.properties
            .get(word)
            .is_some_and(|bits| bits & (1 << property as u32) != 0)
    }

    /// The class of a token alone, before its neighbors are looked at.
    fn word<'a>(&self, text: &'a str, jieba: &Jieba) -> Word<'a> {
        let word = |class, core| Word {
            text,
            core,
            class,
            measure: None,
            either: class == Class::VerbNoun,
            place: false,
        };
        if !text.chars().any(char::is_alphanumeric) {
            let class = if text == "、" {
                Class::List
            } else {
                Class::Break
            };
            return word(class, text);
        }
        if text.chars().all(|c| c.is_ascii_digit()) {
            return word(Class::Numeral, text);
        }
        if let Some(class) = self.classes.get(text) {
            return word(*class, text);
        }
        if Self::is_glued(text) {
            return word(Class::Unknown, text);
        }
        if self.is_date(text) {
            return word(Class::Time, text);
        }
        if let Some((counts, measure)) = self.quantity(text) {
            let class = if counts == Counts::Duration && text.starts_with(['这', '那', '哪']) {
                Class::Time
            } else {
                Class::Quantity(counts)
            };
            return Word {
                measure: Some(measure),
                ..word(class, text)
            };
        }
        let ordinal = text.strip_prefix('第').filter(|rest| !rest.is_empty());
        if ordinal.unwrap_or(text).chars().all(|c| self.is_numeral(c)) {
            return word(Class::Numeral, text);
        }
        for prefix in &self.prefixes {
            if let Some(rest) = text.strip_prefix(prefix)
                && let Some(class) = self.predicative(rest, jieba)
            {
                return word(class, rest);
            }
        }
        if let Some(measure) = self
            .counted_noun(text, jieba)
            .or_else(|| self.counting_verb(text, jieba))
        {
            return Word {
                measure: Some(measure),
                ..word(Class::Unknown, text)
            };
        }
        let tag = tag_of(jieba, text);
        if let Some(tag) = &tag {
            let class = class_of_tag(tag);
            return Word {
                either: class == Class::VerbNoun
                    || (class == Class::Noun && self.is_compound(text, jieba)),
                place: tag == "s",
                ..word(class, text)
            };
        }
        for particle in ["了", "着", "过"] {
            if let Some(rest) = text.strip_suffix(particle)
                && let Some(class) = self.predicative(rest, jieba)
            {
                return word(class, rest);
            }
        }
        for adverb in &self.joined {
            if let Some(rest) = text.strip_prefix(adverb)
                && let Some(class) = self.predicative(rest, jieba)
            {
                return word(class, rest);
            }
        }
        if let Some(rest) = text.strip_suffix('里')
            && tag_of(jieba, rest).is_some_and(|tag| class_of_tag(&tag) == Class::Noun)
        {
            return word(Class::Noun, text);
        }
        if self.is_name(text) {
            return word(Class::Noun, text);
        }
        word(Class::Unknown, text)
    }

    /// The class of what is left of a token without its adverb or its
    /// particle, when that is a verb, an adjective or a modal verb.
    fn predicative(&self, rest: &str, jieba: &Jieba) -> Option<Class> {
        let class = match self.classes.get(rest) {
            Some(class) => *class,
            None => class_of_tag(&tag_of(jieba, rest)?),
        };
        match class {
            Class::Verb | Class::VerbNoun => Some(Class::Verb),
            Class::Adjective | Class::AdjectiveAdverb => Some(Class::Adjective),
            Class::Modal => Some(Class::Modal),
            Class::Noun
            | Class::Pronoun
            | Class::Determiner
            | Class::Numeral
            | Class::Measure
            | Class::Quantity(_)
            | Class::Amount
            | Class::Time
            | Class::Localizer
            | Class::Preposition
            | Class::Adverb
            | Class::Aspect
            | Class::De
            | Class::Di
            | Class::Dei
            | Class::Final
            | Class::ClauseConjunction
            | Class::WordConjunction
            | Class::Phrase
            | Class::List
            | Class::Break
            | Class::Unknown => None,
        }
    }

    /// A token that holds words of two roles, or a pattern left alone:
    /// 我会 and 我要 (jieba's dictionary has such, its HMM makes more),
    /// 跟我来, 好了吗, 有没有 and 去不去.
    fn is_glued(text: &str) -> bool {
        const PRONOUNS: &str = "我你您他她它咱";
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let [(_, first), (_, middle), rest @ ..] = chars.as_slice() else {
            return false;
        };
        let asked = "不没".contains(*middle) && rest.first().is_some_and(|(_, c)| c == first);
        let preposition = "跟给对向和为".contains(*first) && PRONOUNS.contains(*middle);
        let asking = text.ends_with(['吗', '呢', '吧']);
        PRONOUNS.contains(*first) || asked || preposition || asking
    }

    /// A noun of two or three characters that reads as a verb with its
    /// object too: 炒菜, 切肉, 穿衣服, but also 烤鸭 and 出租车.
    fn is_compound(&self, text: &str, jieba: &Jieba) -> bool {
        let bounds: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
        if !(2..=3).contains(&bounds.len()) {
            return false;
        }
        let verb = |word: &str| match self.classes.get(word) {
            Some(class) => *class == Class::Verb,
            None => tag_of(jieba, word).is_some_and(|tag| class_of_tag(&tag) == Class::Verb),
        };
        let noun = |word: &str| match self.classes.get(word) {
            Some(class) => *class == Class::Noun,
            None => tag_of(jieba, word)
                .is_some_and(|tag| tag == "n" || word.chars().count() > 1 && tag.starts_with('n')),
        };
        bounds[1..]
            .iter()
            .any(|split| verb(&text[..*split]) && noun(&text[*split..]))
    }

    fn is_numeral(&self, c: char) -> bool {
        c.is_ascii_digit() || self.classes.get(encoded(c, &mut [0; 4])) == Some(&Class::Numeral)
    }

    /// A numeral or demonstrative with its measure word in one token
    /// (一本, 这个, 三十块, 一公斤): what it counts, and which of its
    /// characters are the measure word.
    fn quantity(&self, text: &str) -> Option<(Counts, Range<usize>)> {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let (_, first) = *chars.first()?;
        if !self.is_numeral(first) && !"这那哪每第".contains(first) {
            return None;
        }
        for split in 1..chars.len() {
            if !self.is_numeral(chars[split - 1].1) && split > 1 {
                break;
            }
            let rest = &text[chars[split].0..];
            let (measure, ends) = match rest.strip_suffix("钱") {
                Some(measure) if !measure.is_empty() => (measure, chars.len() - 1),
                Some(_) | None => (rest, chars.len()),
            };
            if self.has(measure, Property::Measure) {
                let counts = if self.has(measure, Property::Verbal) {
                    Counts::Times
                } else if self.has(measure, Property::Duration) {
                    Counts::Duration
                } else if self.has(measure, Property::Clock) {
                    Counts::Clock
                } else {
                    Counts::Things
                };
                return Some((counts, split..ends));
            }
        }
        None
    }

    /// The measure word of a token that holds a noun besides the numeral or
    /// demonstrative and its measure word: 几本书, 那本书, 一束花. Not of a
    /// word that only looks like one: 三角形, 四年制, 这阵子, 五台山.
    fn counted_noun(&self, text: &str, jieba: &Jieba) -> Option<Range<usize>> {
        let tag = tag_of(jieba, text).unwrap_or_default();
        let place = matches!(tag.as_str(), "ns" | "nt") && !text.starts_with('几');
        if text.starts_with('零') || place {
            return None;
        }
        let noun = |word: &str| match self.classes.get(word) {
            Some(class) => *class == Class::Noun,
            None => tag == "n" || tag_of(jieba, word).is_some_and(|tag| tag.starts_with('n')),
        };
        let bounds = text.char_indices().map(|(at, _)| at).skip(2);
        bounds
            .filter(|split| {
                let rest = &text[*split..];
                noun(rest) && !matches!(rest, "儿" | "子" | "伙" | "手")
            })
            .find_map(|split| {
                let (_, measure) = self.quantity(&text[..split])?;
                let unit: String = text
                    .chars()
                    .skip(measure.start)
                    .take(measure.len())
                    .collect();
                (!self.has(&unit, Property::Unit)).then_some(measure)
            })
    }

    /// The measure word of a token that holds a verb and how much or how
    /// often: 喝一杯, 去一趟. Not of 有一天, a time.
    fn counting_verb(&self, text: &str, jieba: &Jieba) -> Option<Range<usize>> {
        let bounds = text.char_indices().map(|(at, _)| at).enumerate().skip(1);
        bounds
            .filter(|(_, split)| {
                let verb = &text[..*split];
                verb != "有" && self.predicative(verb, jieba) == Some(Class::Verb)
            })
            .find_map(|(before, split)| match self.quantity(&text[split..])? {
                (Counts::Clock, _) => None,
                (_, measure) => Some(before + measure.start..before + measure.end),
            })
    }

    /// Whether the text is the number of a year, not of how many: 2011,
    /// 一九九九.
    fn is_year(&self, text: &str) -> bool {
        text.chars().count() == 4
            && text
                .chars()
                .all(|c| self.is_numeral(c) && !"两十百千万亿几半".contains(c))
    }

    /// Whether the text is a part of a date: 2011年, 五号.
    fn is_date(&self, text: &str) -> bool {
        let numeral = |rest: &str| !rest.is_empty() && rest.chars().all(|c| self.is_numeral(c));
        match text.strip_suffix('年') {
            Some(year) => self.is_year(year),
            None => text.strip_suffix(['月', '号', '日']).is_some_and(numeral),
        }
    }

    /// A token jieba's dictionary does not have is a name when it looks
    /// like one: 小明, 老王, 王小红. Anything else is no word to build on.
    fn is_name(&self, text: &str) -> bool {
        const SURNAMES: &str = "王李张刘陈杨黄赵吴周徐孙马朱胡郭何林高罗郑梁谢宋唐许韩冯邓曹彭曾萧田董潘袁蔡蒋余于杜叶程魏苏吕丁任卢姚沈钟姜崔谭陆汪范金石廖贾夏韦付方白邹孟熊秦邱江尹薛闫段雷侯龙史陶黎贺顾毛郝龚邵";
        let chars: Vec<char> = text.chars().collect();
        let [first, rest @ ..] = chars.as_slice() else {
            return false;
        };
        let shaped = match rest.len() {
            1 => "小老阿".contains(*first) || SURNAMES.contains(*first),
            2 => SURNAMES.contains(*first),
            _ => false,
        };
        shaped
            && chars.iter().all(|c| is_han(*c))
            && !rest
                .iter()
                .any(|c| self.classes.contains_key(encoded(*c, &mut [0; 4])))
    }
}

/// The character as a string to look up, without allocating.
fn encoded(c: char, buffer: &mut [u8; 4]) -> &str {
    c.encode_utf8(buffer)
}

/// The sections of the lexicon's source with each of their words.
fn entries(source: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut section = "";
    source
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(move |line| {
            if let Some(name) = line.strip_prefix('[') {
                section = name.trim_end_matches(']');
                ""
            } else {
                line
            }
            .split_whitespace()
            .map(move |word| (section, word))
        })
}

/// The tag jieba's dictionary has for a token alone, without context (`n`,
/// `v`, `a`…). `None` for what is no word of its dictionary: one its HMM
/// made, or one cut from a longer word.
fn tag_of(jieba: &Jieba, token: &str) -> Option<String> {
    if !jieba.has_word(token) {
        return None;
    }
    match jieba.tag(token, false).as_slice() {
        [only] if only.word == token => Some(only.tag.to_owned()),
        _ => None,
    }
}

fn is_han(c: char) -> bool {
    matches!(u32::from(c), 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x323AF)
}

/// jieba tags each word once, without context, and function words badly:
/// only the open classes are taken from it.
fn class_of_tag(tag: &str) -> Class {
    match tag {
        "n" | "nr" | "ns" | "nt" | "nz" | "ng" | "nrt" | "nrfg" | "s" => Class::Noun,
        "f" => Class::Localizer,
        "t" | "tg" => Class::Time,
        "v" | "vg" | "vi" | "vd" | "vq" => Class::Verb,
        "vn" | "an" => Class::VerbNoun,
        "a" | "ag" | "b" | "z" => Class::Adjective,
        "ad" => Class::AdjectiveAdverb,
        "d" | "dg" | "df" => Class::Adverb,
        "r" | "rr" | "rz" | "rg" => Class::Pronoun,
        "q" => Class::Measure,
        "p" => Class::Preposition,
        "y" => Class::Final,
        "e" | "o" => Class::Phrase,
        _ => Class::Unknown,
    }
}

/// One token as the rules see it.
#[derive(Debug)]
struct Word<'a> {
    text: &'a str,
    /// The token without the adverb it begins with or the particle it
    /// ends with: the word the lexicon's properties are asked of.
    core: &'a str,
    class: Class,
    measure: Option<Range<usize>>,
    /// A verb or a noun, whichever [`settle`] made of it: jieba's `vn`,
    /// and a noun that reads as a verb with its object (炒菜).
    either: bool,
    /// A place word (车上, 乡下): no noun's attributive without 的.
    place: bool,
}

/// Decides the classes that depend on the neighbors.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a rule names the few classes it is about; the others fall through"
)]
fn settle(words: &mut [Word<'_>], lexicon: &Lexicon) {
    let class = |words: &[Word<'_>], at: usize| words.get(at).map_or(Class::Break, |w| w.class);
    let before = |words: &[Word<'_>], at: usize| match at.checked_sub(1) {
        Some(at) => words[at].class,
        None => Class::Break,
    };
    for at in 0..words.len() {
        let (previous, next) = (before(words, at), class(words, at + 1));
        let text = words[at].text;
        if settle_date(words, at, lexicon) || settle_counted(words, at, lexicon) {
            continue;
        }
        if let Some(class) = reread(words, at, lexicon).or_else(|| reread_named(words, at, lexicon))
        {
            words[at].class = class;
            continue;
        }
        words[at].class = match words[at].class {
            Class::Measure => Class::Noun,
            Class::Verb if text == "有" && next == Class::De => Class::Adjective,
            Class::Preposition if text == "在" && matches!(next, Class::Verb | Class::VerbNoun) => {
                Class::Adverb
            }
            Class::WordConjunction
                if matches!(
                    previous,
                    Class::Adverb | Class::Modal | Class::Break | Class::ClauseConjunction
                ) =>
            {
                Class::Preposition
            }
            Class::Localizer
                if text == "上"
                    && (previous == Class::Pronoun
                        || at.checked_sub(1).is_some_and(|before| {
                            lexicon.has(words[before].core, Property::Close)
                        })
                        || matches!(
                            next,
                            Class::Noun
                                | Class::VerbNoun
                                | Class::Pronoun
                                | Class::Numeral
                                | Class::Quantity(_)
                                | Class::Determiner
                                | Class::Adjective
                        )) =>
            {
                Class::Unknown
            }
            Class::Localizer
                if !matches!(
                    previous,
                    Class::Noun | Class::Pronoun | Class::Time | Class::Localizer
                ) =>
            {
                if text.chars().count() > 1 {
                    words[at].place = true;
                    Class::Noun
                } else {
                    Class::Unknown
                }
            }
            Class::AdjectiveAdverb => match next {
                Class::Verb | Class::VerbNoun | Class::Modal | Class::Preposition => Class::Adverb,
                _ => Class::Adjective,
            },
            Class::Verb
                if text == "等"
                    && at >= 2
                    && matches!(words[at - 2].class, Class::List | Class::WordConjunction) =>
            {
                Class::Unknown
            }
            Class::Adjective if previous == Class::De && compares(words, at) => Class::Adjective,
            Class::Verb | Class::VerbNoun | Class::Adjective
                if previous == Class::De && !matches!(next, Class::Noun | Class::De) =>
            {
                Class::Noun
            }
            other => other,
        };
    }
    settle_by_clause(words, lexicon);
}

/// The class of a word that jieba tags as one class and its neighbors
/// show to be another, if it is such a word.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a rule names the few classes it is about; the others fall through"
)]
fn reread(words: &[Word<'_>], at: usize, lexicon: &Lexicon) -> Option<Class> {
    let word = &words[at];
    let next = words.get(at + 1);
    let next_class = next.map_or(Class::Break, |word| word.class);
    let before = at.checked_sub(1).map(|before| &words[before]);
    let numeral =
        before.is_some_and(|before| before.text.starts_with(|c: char| lexicon.is_numeral(c)));
    let measured =
        numeral && before.is_some_and(|before| before.class == Class::Quantity(Counts::Things));
    let counted = measured || numeral && before.is_some_and(|before| before.class == Class::Amount);
    let many = before.is_some_and(|before| matches!(before.text, "很多" | "不少" | "许多"));
    match word.class {
        Class::Verb | Class::VerbNoun
            if (counted || many) && !matches!(word.text, "是" | "有" | "在") =>
        {
            Some(Class::Noun)
        }
        Class::Adjective if measured && matches!(next_class, Class::Break | Class::Final) => {
            Some(Class::Noun)
        }
        Class::Verb if word.text == "没有" && asks(words, at, lexicon) => Some(Class::Final),
        Class::Verb
            if word.text == "没有"
                && matches!(next_class, Class::Verb | Class::VerbNoun | Class::Modal) =>
        {
            Some(Class::Adverb)
        }
        Class::Adverb if word.text == "还" && next.is_some_and(|next| next.text == "回") => {
            Some(Class::Unknown)
        }
        _ => None,
    }
}

/// Decides whether the word at `at` is part of a date, alone or with the
/// numeral before it (2011 年), and says so. 三号 before a noun is no date
/// (三号楼), and of no class the rules know.
fn settle_date(words: &mut [Word<'_>], at: usize, lexicon: &Lexicon) -> bool {
    let text = words[at].text;
    if let Some(before) = at.checked_sub(1)
        && words[before].class == Class::Numeral
        && lexicon.is_date(&format!("{}{text}", words[before].text))
    {
        words[before].class = Class::Time;
        words[at].class = Class::Time;
        words[at].measure = None;
    }
    let named = words
        .get(at + 1)
        .is_some_and(|word| word.class == Class::Noun);
    if words[at].class == Class::Time && text.ends_with('号') && named {
        words[at].class = Class::Unknown;
    }
    words[at].class == Class::Time
}

/// Decides whether the word at `at` is a measure word, or one with its noun
/// (两 本书), by what stands before it, and says so.
fn settle_counted(words: &mut [Word<'_>], at: usize, lexicon: &Lexicon) -> bool {
    let Some(before) = at.checked_sub(1).map(|before| &words[before]) else {
        return false;
    };
    let sized = before.class == Class::Adjective
        && before.text.chars().count() == 1
        && at >= 2
        && words[at - 2].class == Class::Numeral;
    let pointed = before.class == Class::Determiner && "这那哪每".contains(before.text);
    let text = words[at].text;
    let measure = lexicon.has(text, Property::Measure);
    if !(before.class == Class::Numeral || sized || pointed)
        || !(measure || lexicon.has(text, Property::MeasureNoun))
    {
        return false;
    }
    let (class, end) = if measure {
        (Class::Measure, text.chars().count())
    } else {
        (Class::Noun, 1)
    };
    words[at].class = class;
    words[at].measure = Some(0..end);
    true
}

/// Whether 没有 at `at` only asks, as 吗 does: at the end, after a verb
/// (你吃过没有). Not what is said, thought or seen (他说没有).
fn asks(words: &[Word<'_>], at: usize, lexicon: &Lexicon) -> bool {
    let ends = words
        .get(at + 1)
        .is_none_or(|word| matches!(word.class, Class::Break | Class::Final));
    let earlier = &words[clause_around(words, at).start..at];
    let said = earlier
        .last()
        .is_some_and(|word| matches!(word.class, Class::Adverb | Class::Modal));
    let done = |word: &Word<'_>| word.class == Class::Aspect || word.text.ends_with('过');
    let verb = |word: &Word<'_>| word.class == Class::Verb;
    let reports = |word: &Word<'_>| verb(word) && lexicon.has(word.core, Property::TakesVerb);
    ends && !said
        && (earlier.iter().any(done) || earlier.iter().any(verb) && !earlier.iter().any(reports))
}

/// Whether 比 or 没有 stands before the word at `at` in its clause: an
/// adjective after 的 is then what is compared (没有你的大), not a noun.
fn compares(words: &[Word<'_>], at: usize) -> bool {
    words[clause_around(words, at).start..at]
        .iter()
        .any(|word| matches!(word.text, "比" | "没有"))
}

/// The class of a few words that each have a rule of their own, as their
/// neighbors have it: 这样 is an adverb in 这样做 and the predicate in
/// 他总是这样, 多 an adverb in 多大, 难 in 很难写, 一样 in 一样高, 一点 in
/// 一点也不冷, 没 the verb in 没时间, 想 in 越想越生气. 看来 and its like only
/// open a clause, 来 only joins the two verbs of 用筷子来吃饭, and 来说
/// belongs to the noun phrase in 对我来说.
fn reread_named(words: &[Word<'_>], at: usize, lexicon: &Lexicon) -> Option<Class> {
    let class = |at: usize| words.get(at).map_or(Class::Break, |word| word.class);
    let text = |at: usize| words.get(at).map_or("", |word| word.text);
    let ends = |at: usize| matches!(class(at), Class::Break | Class::Final | Class::Aspect);
    let earlier = |wanted: &[&str]| {
        (clause_around(words, at).start..at).any(|other| wanted.contains(&text(other)))
    };
    let previous = at.checked_sub(1).map_or(Class::Break, class);
    let opens = matches!(previous, Class::Break | Class::ClauseConjunction);
    let next = class(at + 1);
    let verb = matches!(next, Class::Verb | Class::VerbNoun);
    let adjective = matches!(next, Class::Adjective | Class::AdjectiveAdverb);
    let word = words[at].text;
    let titled =
        lexicon.has(text(at + 1), Property::Title) || at > 0 && matches!(text(at - 1), "小" | "老");
    if titled && lexicon.has(word, Property::Surname) {
        return Some(Class::Noun);
    }
    match word {
        "这样" | "那样" => {
            let done = verb
                && !matches!(text(at + 1), "是" | "有" | "没有")
                && !lexicon.has(text(at + 1), Property::Pivotal);
            if done {
                Some(Class::Adverb)
            } else {
                (matches!(previous, Class::Modal | Class::Adverb) && ends(at + 1))
                    .then_some(Class::Adjective)
            }
        }
        "一样" => (verb || adjective).then_some(Class::Adverb),
        "多" => (adjective && ends(at + 2)).then_some(Class::Adverb),
        "难" | "好" | "容易" => {
            let done = next == Class::Verb && !lexicon.has(text(at + 1), Property::Motion);
            (done && ends(at + 2)).then_some(Class::Adverb)
        }
        "一点" | "一点儿" => matches!(text(at + 1), "也" | "都").then_some(Class::Adverb),
        "来" => (verb && earlier(&["用"])).then_some(Class::Aspect),
        "来说" | "而言" => earlier(&["对", "对于"]).then_some(Class::Localizer),
        "没" => {
            let thing = words.get(at + 1).is_some_and(|word| !word.either);
            (next == Class::Noun && thing).then_some(Class::Verb)
        }
        "想" => (at > 0 && text(at - 1) == "越").then_some(Class::Verb),
        "为" => (text(at + 1) == "人").then_some(Class::Unknown),
        "要" => (opens && text(at + 1) == "不").then_some(Class::Unknown),
        _ if opens && text(at + 1) == "，" => {
            (lexicon.has(word, Property::Aside)).then_some(Class::ClauseConjunction)
        }
        _ => (opens && lexicon.has(word, Property::Opener) && !ends(at + 1))
            .then_some(Class::ClauseConjunction),
    }
}

/// Decides the classes that depend on the whole clause, after
/// [`settle`] has looked at the neighbors.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a rule names the few classes it is about; the others fall through"
)]
fn settle_by_clause(words: &mut [Word<'_>], lexicon: &Lexicon) {
    let class = |words: &[Word<'_>], at: usize| words.get(at).map_or(Class::Break, |w| w.class);
    for at in 0..words.len() {
        let previous = at.checked_sub(1).map_or(Class::Break, |at| words[at].class);
        let next = class(words, at + 1);
        let ends = matches!(
            class(words, at + 2),
            Class::Break | Class::Final | Class::Aspect
        );
        if lexicon.has(words[at].text, Property::Degree)
            && matches!(next, Class::Noun | Class::VerbNoun)
            && ends
        {
            words[at + 1].class = Class::Adjective;
        }
        let clause = clause_around(words, at);
        if words[at].text == "只有" && has_only(words, at, clause.clone()) {
            words[at].class = Class::Verb;
            words[at].core = "有";
        }
        let others = clause.clone().any(|other| {
            other != at
                && matches!(
                    words[other].class,
                    Class::Verb | Class::Adjective | Class::Modal | Class::Preposition
                )
        });
        if words[at].class == Class::Noun
            && words[at].either
            && !others
            && matches!(
                previous,
                Class::Pronoun | Class::Noun | Class::Adverb | Class::Time
            )
        {
            words[at].class = Class::Verb;
        }
        if words[at].class == Class::VerbNoun {
            let moved = (clause.start..at).any(|other| {
                words[other].class == Class::Verb
                    && lexicon.has(words[other].core, Property::Motion)
            });
            let after_motion =
                previous == Class::Verb && lexicon.has(words[at - 1].core, Property::Motion);
            words[at].class = match previous {
                Class::Verb if after_motion => Class::Verb,
                Class::Verb
                | Class::Aspect
                | Class::De
                | Class::Preposition
                | Class::Quantity(_)
                | Class::Measure
                | Class::Determiner
                | Class::Amount => Class::Noun,
                Class::Modal if next != Class::Noun => Class::Verb,
                _ if !others || moved || is_sole_verb(words, at, clause) => Class::Verb,
                _ => Class::Unknown,
            };
        }
    }
}

/// Whether 只有 at `at` says what there only is (我只有十块钱): after a
/// subject, with a noun phrase and no predicate after it. Elsewhere it is
/// the conjunction (只有努力，才…).
fn has_only(words: &[Word<'_>], at: usize, clause: Range<usize>) -> bool {
    let counted = |class| {
        matches!(
            class,
            Class::Noun
                | Class::Numeral
                | Class::Determiner
                | Class::Amount
                | Class::Quantity(Counts::Things)
        )
    };
    at > clause.start
        && words.get(at + 1).is_some_and(|word| counted(word.class))
        && !words[at + 1..clause.end]
            .iter()
            .any(|word| matches!(word.class, Class::Verb | Class::Modal | Class::Adverb))
}

/// Whether the word at `at`, a verb or a noun, is the one word of its
/// clause that can be the predicate: only modal verbs and the prepositions
/// of a place or a person stand beside it (我在银行工作).
fn is_sole_verb(words: &[Word<'_>], at: usize, clause: Range<usize>) -> bool {
    let next = words.get(at + 1).map_or(Class::Break, |word| word.class);
    !matches!(next, Class::De | Class::Localizer)
        && clause
            .filter(|other| *other != at)
            .map(|other| &words[other])
            .all(|other| {
                let beside = matches!(other.text, "在" | "跟" | "给" | "为" | "替" | "向");
                !matches!(
                    other.class,
                    Class::Verb | Class::Adjective | Class::VerbNoun
                ) && (other.class != Class::Preposition || beside)
            })
}

/// The clause a word is in, as indices of the words.
fn clause_around(words: &[Word<'_>], at: usize) -> Range<usize> {
    let start = words[..at]
        .iter()
        .rposition(|word| word.class == Class::Break)
        .map_or(0, |found| found + 1);
    let end = words[at..]
        .iter()
        .position(|word| word.class == Class::Break)
        .map_or(words.len(), |found| at + found);
    start..end
}

/// The clauses of a sentence: they end at punctuation other than 、, and
/// a conjunction that joins clauses begins one.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a rule names the few classes it is about; the others fall through"
)]
fn clause_ranges(words: &[Word<'_>]) -> Vec<Range<usize>> {
    let mut clauses = Vec::new();
    let mut start = None;
    for (at, word) in words.iter().enumerate() {
        let ends = match word.class {
            Class::Break => true,
            Class::ClauseConjunction => start.is_some(),
            _ => false,
        };
        if ends && let Some(start) = start.take() {
            clauses.push(start..at);
        }
        if word.class != Class::Break && start.is_none() {
            start = Some(at);
        }
    }
    if let Some(start) = start {
        clauses.push(start..words.len());
    }
    clauses
}

/// A role on a run of tokens.
#[derive(Debug)]
struct Mark {
    at: Range<usize>,
    role: Role,
    kind: Kind,
}

/// What a mark is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A head word: it stands alone.
    Head,
    /// A word of a modifier: modifiers of one role in a row are one group.
    Modifier,
    /// A phrase whose words have marks of their own.
    Phrase,
}

/// The marks as role groups: in order, the runs of one modifier role
/// joined.
fn groups(mut marks: Vec<Mark>) -> Vec<RoleGroup> {
    marks.sort_by_key(|mark| mark.at.start);
    let mut groups: Vec<(RoleGroup, Kind)> = Vec::new();
    for mark in marks {
        if let Some((last, kind)) = groups.last_mut()
            && *kind == Kind::Modifier
            && mark.kind == Kind::Modifier
            && last.role == mark.role
            && last.tokens.end == mark.at.start
        {
            last.tokens.end = mark.at.end;
            continue;
        }
        let group = RoleGroup {
            role: mark.role,
            tokens: mark.at,
        };
        groups.push((group, mark.kind));
    }
    groups.into_iter().map(|(group, _)| group).collect()
}

/// A noun phrase, or several joined: positions in the clause.
#[derive(Debug)]
struct NounPhrase {
    end: usize,
    modifiers: Vec<usize>,
    /// Each head with its localizers.
    heads: Vec<Range<usize>>,
    /// A place: a noun with a localizer, or 这儿.
    place: bool,
    /// A time word with its modifiers: 这个周末, 北京的冬天.
    time: bool,
    /// A noun modifies the next one without 的 (中国菜, 学生书).
    bare: bool,
}

/// What stands before the predicate, as far as its role waits for the
/// predicate to be known.
#[derive(Default)]
struct Before {
    phrases: Vec<NounPhrase>,
    times: Vec<Range<usize>>,
    /// An adverb, a modal verb or a prepositional phrase was there.
    adverbial: bool,
}

/// The rules over one clause.
struct Parser<'a> {
    words: &'a [Word<'a>],
    lexicon: &'a Lexicon,
    /// The clause is the object of a verb outside it.
    nested: bool,
    /// A conjunction, not punctuation, ends the clause: what follows may
    /// belong to it (医生说我只要多休息…).
    cut: bool,
    /// A comma ends the clause: a prepositional phrase alone belongs to
    /// what follows (除了他，…).
    leads: bool,
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a rule names the few classes it is about; the others fall through"
)]
impl Parser<'_> {
    fn class(&self, at: usize) -> Class {
        self.words.get(at).map_or(Class::Break, |word| word.class)
    }

    fn has(&self, at: usize, property: Property) -> bool {
        self.words
            .get(at)
            .is_some_and(|word| self.lexicon.has(word.core, property))
    }

    /// 是 or 有 with or without its adverb (不是, 没有).
    fn is_being(&self, at: usize) -> bool {
        self.words
            .get(at)
            .is_some_and(|word| matches!(word.core, "是" | "有" | "没有" | "没" | "在"))
    }

    fn parse(&self) -> Result<Vec<Mark>, GaveUp> {
        self.refuse()?;
        let mut marks = Vec::new();
        let mut at = 0;
        while matches!(self.class(at), Class::ClauseConjunction | Class::Phrase) {
            at += 1;
        }
        if self.leads && self.is_prepositional(at)? {
            marks.extend((at..self.words.len()).map(modifier(Role::Adverbial)));
            return Ok(marks);
        }
        let before = self.before_predicate(&mut at, &mut marks)?;
        let first = at;
        self.predicates(&mut at, &before, &mut marks)?;
        while matches!(self.class(at), Class::Final | Class::Aspect) {
            at += 1;
        }
        if at != self.words.len() {
            return Err(GaveUp::LeftOver);
        }
        self.subject(before, first, &mut marks)?;
        Ok(marks)
    }

    /// Whether the clause from `at` on is one prepositional phrase
    /// (除了他, 对我来说). Not one of a preposition that is a verb too
    /// (给你, 在学校).
    fn is_prepositional(&self, at: usize) -> Result<bool, GaveUp> {
        if self.class(at) != Class::Preposition || self.has(at, Property::PrepositionVerb) {
            return Ok(false);
        }
        let phrase = self.noun_phrase(at + 1)?;
        Ok(phrase.is_some_and(|phrase| phrase.end == self.words.len()))
    }

    /// Where the words of a time in a row end, when they begin at `at` and
    /// modify no noun: 昨天 晚上, 2011 年.
    fn time(&self, at: usize) -> Option<usize> {
        let mut end = at;
        while matches!(
            self.class(end),
            Class::Time | Class::Quantity(Counts::Clock)
        ) {
            end += 1;
        }
        (end > at && self.class(end) != Class::De).then_some(end)
    }

    /// Where what the subject is compared with ends, when it begins at
    /// `at`, before the adjective: 比昨天, 没有你, 没有你那么.
    fn compared(&self, at: usize) -> Result<Option<usize>, GaveUp> {
        let with = |at: usize| {
            Ok(match self.time(at) {
                Some(end) => Some(end),
                None => self.noun_phrase(at)?.map(|phrase| phrase.end),
            })
        };
        let text = self.words.get(at).map_or("", |word| word.text);
        match text {
            "比" => with(at + 1),
            "没有" => {
                let Some(mut end) = with(at + 1)? else {
                    return Ok(None);
                };
                if self
                    .words
                    .get(end)
                    .is_some_and(|word| matches!(word.text, "这么" | "那么"))
                {
                    end += 1;
                }
                let last = matches!(
                    self.class(end + 1),
                    Class::Break | Class::Final | Class::Aspect
                );
                Ok((self.class(end) == Class::Adjective && last).then_some(end))
            }
            _ => Ok(None),
        }
    }

    /// Whether the word at `at` is asked about by its own negation: 会不会
    /// as 会 and 不会, or as three words.
    fn is_asked(&self, at: usize) -> bool {
        let text = |at: usize| self.words.get(at).map_or("", |word| word.text);
        let negated = |other: &str| {
            other
                .strip_prefix(['不', '没'])
                .is_some_and(|rest| rest == text(at))
        };
        self.class(at) != Class::Break
            && (negated(text(at + 1))
                || matches!(text(at + 1), "不" | "没") && text(at + 2) == text(at))
    }

    /// Whether the word at `at` begins what there is not even one of, an
    /// object before its verb: 一个朋友也没有, 一口水都没喝. So is 什么 or
    /// 哪儿 before 也 or 都: 什么都没有.
    fn is_not_even(&self, at: usize) -> bool {
        let one = self.words[at].text.starts_with('一')
            && matches!(self.class(at), Class::Quantity(_) | Class::Numeral);
        let end =
            (at..self.words.len()).find(|other| matches!(self.words[*other].text, "也" | "都"));
        let any = matches!(self.words[at].text, "什么" | "哪儿" | "哪里") && end == Some(at + 1);
        any || one
            && end.is_some_and(|end| {
                let verb = |at: usize| matches!(self.class(at), Class::Verb | Class::Modal);
                let negative = |word: &Word<'_>| word.text.starts_with(['不', '没']);
                !(at..end).any(verb) && self.words.get(end + 1).is_some_and(negative)
            })
    }

    /// Whether the word at `at` counts something or how often, and no noun
    /// tells which: 批评了一顿, 吃了三顿.
    fn is_bare_count(&self, at: usize) -> bool {
        matches!(self.class(at), Class::Quantity(_) | Class::Measure)
            && self.words[at].text.ends_with(['顿', '番', '阵', '场'])
            && matches!(
                self.class(at + 1),
                Class::Break | Class::Final | Class::Aspect
            )
    }

    /// The pattern that begins with the word at `at` and is left alone.
    fn refusal(&self, at: usize) -> Option<GaveUp> {
        let distant = self.class(at) == Class::Time
            && matches!(
                self.class(at + 1),
                Class::Determiner | Class::Quantity(Counts::Things)
            )
            && self.words[at + 1].text.starts_with('那');
        if self.is_asked(at) {
            Some(GaveUp::VerbCopied)
        } else if self.is_not_even(at) {
            Some(GaveUp::Topic)
        } else if self.is_bare_count(at) {
            Some(GaveUp::LeftOver)
        } else {
            distant.then_some(GaveUp::Setting)
        }
    }

    /// The patterns that are noticed in order to be left alone.
    fn refuse(&self) -> Result<(), GaveUp> {
        if self.words.iter().any(|word| word.class == Class::Unknown) {
            return Err(GaveUp::UnknownWord);
        }
        let content: Vec<usize> = (0..self.words.len())
            .filter(|at| self.class(*at).is_content())
            .collect();
        if let [only] = content.as_slice()
            && self.class(*only) == Class::Adjective
            && self.words[*only].core == self.words[*only].text
        {
            return Err(GaveUp::OneWord);
        }
        if let Some(reason) = (0..self.words.len()).find_map(|at| self.refusal(at)) {
            return Err(reason);
        }
        let verb = |at: usize| matches!(self.class(at), Class::Verb | Class::Modal);
        for at in (0..self.words.len()).filter(|at| self.class(*at) == Class::Verb) {
            let core = self.words[at].core;
            if (at + 1..self.words.len()).any(|other| self.words[other].core == core) {
                return Err(GaveUp::VerbCopied);
            }
        }
        let within = |at: usize| {
            let placed = |at: usize| self.class(at) == Class::Preposition;
            (0..at).any(verb) || at > 0 && self.class(at - 1) == Class::De && (0..at).any(placed)
        };
        if content
            .iter()
            .any(|at| self.has(*at, Property::Subordinator) && within(*at))
        {
            return Err(GaveUp::Subordinate);
        }
        for at in 0..self.words.len() {
            if self.class(at) != Class::De {
                continue;
            }
            let Some(previous) = at.checked_sub(1) else {
                return Err(GaveUp::DeWithoutNoun);
            };
            match self.class(previous) {
                Class::Noun => {
                    let mut verb = previous.checked_sub(1);
                    while let Some(found) = verb
                        && self.class(found) == Class::Aspect
                    {
                        verb = found.checked_sub(1);
                    }
                    if let Some(verb) = verb
                        && self.class(verb) == Class::Verb
                        && !self.is_being(verb)
                    {
                        return Err(GaveUp::RelativeClause);
                    }
                }
                Class::Pronoun => {
                    if let Some(before) = previous.checked_sub(1)
                        && self.has(before, Property::DoubleObject)
                    {
                        return Err(GaveUp::RelativeClause);
                    }
                }
                Class::Time
                | Class::Adjective
                | Class::Localizer
                | Class::Quantity(_)
                | Class::Amount => {}
                Class::Determiner
                | Class::Numeral
                | Class::Measure
                | Class::Verb
                | Class::VerbNoun
                | Class::AdjectiveAdverb
                | Class::Preposition
                | Class::Adverb
                | Class::Modal
                | Class::Aspect
                | Class::De
                | Class::Di
                | Class::Dei
                | Class::Final
                | Class::ClauseConjunction
                | Class::WordConjunction
                | Class::Phrase
                | Class::List
                | Class::Break
                | Class::Unknown => return Err(GaveUp::RelativeClause),
            }
        }
        Ok(())
    }

    /// Whether a predicate can still come from `from` on.
    fn predicate_from(&self, from: usize) -> bool {
        (from..self.words.len()).any(|at| match self.class(at) {
            Class::Verb | Class::Modal => true,
            Class::Adjective => !matches!(self.class(at + 1), Class::Noun | Class::De),
            Class::Preposition => self.has(at, Property::PrepositionVerb),
            _ => false,
        })
    }

    /// Whether a noun can begin at `at`, for what counts it.
    fn noun_from(&self, at: usize) -> bool {
        match self.class(at) {
            Class::Noun | Class::Time => true,
            Class::Adjective => matches!(self.class(at + 1), Class::Noun | Class::De),
            Class::Adverb => {
                self.class(at + 1) == Class::Adjective && self.class(at + 2) == Class::De
            }
            _ => false,
        }
    }

    /// Where a numeral with its measure word, a demonstrative or an
    /// amount ends, when one begins at `at`.
    fn counting(&self, at: usize) -> Option<usize> {
        let measure = |at: usize| {
            self.class(at) == Class::Measure
                && !self.has(at, Property::Verbal)
                && !self.has(at, Property::Clock)
        };
        match self.class(at) {
            Class::Quantity(Counts::Things) | Class::Amount => Some(at + 1),
            Class::Determiner => {
                let mut end = at + 1;
                if self.class(end) == Class::Numeral {
                    end += 1;
                }
                if measure(end) {
                    end += 1;
                }
                Some(end)
            }
            Class::Numeral if measure(at + 1) => Some(at + 2),
            Class::Numeral if self.has(at + 1, Property::MeasureNoun) => Some(at + 1),
            Class::Numeral if self.class(at + 1) == Class::Adjective && measure(at + 2) => {
                Some(at + 3)
            }
            _ => None,
        }
    }

    /// Whether the word at `at` is one name with the next: 王老师, 小李.
    fn begins_name(&self, at: usize) -> bool {
        self.has(at, Property::Surname) && self.has(at + 1, Property::Title)
            || matches!(self.words.get(at).map(|word| word.text), Some("小" | "老"))
                && self.has(at + 1, Property::Surname)
    }

    /// One noun phrase from `start`: its modifiers, then its head.
    /// `None` when none begins there.
    fn noun_phrase_one(&self, start: usize) -> Result<Option<NounPhrase>, GaveUp> {
        let mut at = start;
        let mut modifiers = Vec::new();
        let mut bare_noun = false;
        let mut name = None;
        loop {
            if self.begins_name(at) {
                name.get_or_insert(at);
                at += 1;
                continue;
            }
            let class = self.class(at);
            match class {
                Class::Adverb
                    if self.class(at + 1) == Class::Adjective
                        && self.class(at + 2) == Class::De =>
                {
                    modifiers.extend(at..at + 3);
                    at += 3;
                }
                Class::Adjective if self.class(at + 1) == Class::De => {
                    modifiers.extend(at..at + 2);
                    at += 2;
                }
                Class::Adjective if self.class(at + 1) == Class::Noun => {
                    modifiers.push(at);
                    at += 1;
                }
                Class::Noun | Class::Pronoun | Class::Time => {
                    let mut end = at + 1;
                    if self.words.get(end).is_some_and(|word| word.text == "们") {
                        end += 1;
                    }
                    while class == Class::Time && self.class(end) == Class::Time {
                        end += 1;
                    }
                    let plural = end;
                    while self.class(end) == Class::Localizer {
                        end += 1;
                    }
                    if self.class(end) == Class::De {
                        modifiers.extend(name.take().unwrap_or(at)..=end);
                        at = end + 1;
                        continue;
                    }
                    let bare = end == at + 1 && self.is_bare_modifier(at, !modifiers.is_empty());
                    if bare {
                        modifiers.extend(name.take().unwrap_or(at)..=at);
                        at += 1;
                        bare_noun |= class == Class::Noun;
                        continue;
                    }
                    if class == Class::Time && modifiers.is_empty() {
                        return Ok(None);
                    }
                    let text = self.words[at].text;
                    let place = end > plural
                        || self.words[at].place
                        || matches!(text, "这儿" | "那儿" | "这里" | "那里")
                        || (class == Class::Noun && text.ends_with('里'));
                    return Ok(Some(NounPhrase {
                        end,
                        modifiers,
                        heads: std::iter::once(name.unwrap_or(at)..end).collect(),
                        place,
                        time: class == Class::Time,
                        bare: bare_noun,
                    }));
                }
                Class::Quantity(Counts::Things)
                | Class::Amount
                | Class::Determiner
                | Class::Numeral => {
                    let Some(end) = self.counting(at) else { break };
                    if self.noun_from(end) {
                        modifiers.extend(at..end);
                        at = end;
                    } else if modifiers.is_empty() {
                        return Ok(Some(NounPhrase {
                            end,
                            modifiers,
                            heads: std::iter::once(at..end).collect(),
                            place: false,
                            time: false,
                            bare: false,
                        }));
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        if modifiers.is_empty() {
            Ok(None)
        } else {
            Err(GaveUp::DeWithoutNoun)
        }
    }

    /// Whether a noun or a pronoun with 的 modifies the phrase. After 和 it
    /// may be only half of the owner: 爸爸和妈妈的房间.
    fn is_owned(&self, phrase: &NounPhrase) -> bool {
        phrase.modifiers.windows(2).any(|pair| {
            self.class(pair[1]) == Class::De
                && matches!(self.class(pair[0]), Class::Noun | Class::Pronoun)
        })
    }

    /// A noun phrase from `start`, with those joined to it by 和 or 、.
    fn noun_phrase(&self, start: usize) -> Result<Option<NounPhrase>, GaveUp> {
        let Some(mut phrase) = self.noun_phrase_one(start)? else {
            return Ok(None);
        };
        while matches!(self.class(phrase.end), Class::WordConjunction | Class::List) {
            let Some(more) = self.noun_phrase_one(phrase.end + 1)? else {
                break;
            };
            if more.heads.iter().any(|head| self.words[head.start].either) {
                return Err(GaveUp::UnknownWord);
            }
            if !self.is_owned(&phrase) && self.is_owned(&more) {
                return Err(GaveUp::LeftOver);
            }
            phrase.end = more.end;
            phrase.modifiers.extend(more.modifiers);
            phrase.heads.extend(more.heads);
            phrase.place &= more.place;
            phrase.bare |= more.bare;
        }
        Ok(Some(phrase))
    }

    /// What stands before the predicate. Adverbials are marked at once;
    /// noun phrases and time words wait for [`Self::subject`].
    fn before_predicate(&self, at: &mut usize, marks: &mut Vec<Mark>) -> Result<Before, GaveUp> {
        let mut before = Before::default();
        let mut closed = false;
        loop {
            let class = self.class(*at);
            if let Some(end) = self.manner(*at) {
                marks.extend((*at..end).map(modifier(Role::Adverbial)));
                (*at, closed) = (end, true);
            } else if let Some(end) = self.time(*at) {
                before.times.push(*at..end);
                *at = end;
            } else if !(before.phrases.is_empty() && before.times.is_empty())
                && let Some(end) = self.compared(*at)?
                && self.predicate_from(end)
            {
                marks.extend((*at..end).map(modifier(Role::Adverbial)));
                (*at, closed, before.adverbial) = (end, true, true);
            } else if !closed && let Some(phrase) = self.noun_phrase(*at)? {
                *at = phrase.end;
                if phrase.time {
                    marks.extend(
                        phrase
                            .modifiers
                            .iter()
                            .copied()
                            .map(modifier(Role::Attributive)),
                    );
                    before.times.extend(phrase.heads);
                } else {
                    before.phrases.push(phrase);
                }
            } else {
                let end = match class {
                    Class::Adverb => *at + 1,
                    Class::Modal if self.predicate_from(*at + 1) => *at + 1,
                    Class::Preposition => {
                        let Some(phrase) = self.noun_phrase(*at + 1)? else {
                            return Err(GaveUp::LeftOver);
                        };
                        if !self.predicate_from(phrase.end) {
                            break;
                        }
                        phrase.end
                    }
                    _ => break,
                };
                marks.extend((*at..end).map(modifier(Role::Adverbial)));
                closed |=
                    class == Class::Modal || (class == Class::Adverb && !before.phrases.is_empty());
                before.adverbial = true;
                *at = end;
            }
        }
        Ok(before)
    }

    /// X 地 before a verb: where it ends, when it begins at `at`.
    fn manner(&self, at: usize) -> Option<usize> {
        let adjective = match self.class(at) {
            Class::Adverb => at + 1,
            _ => at,
        };
        (self.class(adjective) == Class::Adjective && self.class(adjective + 1) == Class::Di)
            .then_some(adjective + 2)
    }

    /// The predicate with its complement and object, and what follows it
    /// in a row: verbs (去商店买东西), or adjectives and verbs that each
    /// have a 又 or 越 (又便宜又好吃, 越吃越胖).
    fn predicates(
        &self,
        at: &mut usize,
        before: &Before,
        marks: &mut Vec<Mark>,
    ) -> Result<(), GaveUp> {
        let aspects = |at: &mut usize| {
            while self.class(*at) == Class::Aspect {
                *at += 1;
            }
        };
        loop {
            let verb = *at;
            match self.class(verb) {
                Class::Adjective => {
                    self.adjective(at, marks)?;
                    if !self.is_repeated(verb, *at) {
                        return Ok(());
                    }
                    marks.push(modifier(Role::Adverbial)(*at));
                    *at += 1;
                    continue;
                }
                Class::Verb => {}
                Class::Modal if self.has(verb, Property::ModalVerb) => {}
                Class::Preposition
                    if self.has(verb, Property::PrepositionVerb)
                        && (!before.phrases.is_empty() || before.adverbial) => {}
                _ => return Err(GaveUp::NoPredicate),
            }
            marks.push(head(verb..verb + 1, Role::Predicate));
            *at += 1;
            aspects(at);
            let bare = !self.words[verb + 1..*at]
                .iter()
                .any(|word| word.text == "着");
            let either = self.words.get(*at).is_some_and(|word| word.either);
            if either && self.has(verb, Property::TakesVerb) {
                return Err(GaveUp::VerbObject);
            }
            let completed = self.completes(*at)
                && !(self.has(verb, Property::TakesVerb) && self.class(*at) == Class::Adjective);
            let lasted = if completed {
                self.complement(verb, at, marks)?
            } else {
                false
            };
            if self.class(*at) == Class::Dei {
                return self.degree(at, marks);
            }
            let resulting = self.class(*at) == Class::Preposition && self.resulting(*at).is_ok();
            if self.predicate_from(*at) && !resulting {
                if self.has(verb, Property::Pivotal) {
                    *at = self.pivot(*at, marks)?;
                    continue;
                }
                if self.has(verb, Property::TakesVerb)
                    && bare
                    && !self.has(verb, Property::DoubleObject)
                {
                    let led = verb > 0
                        && (before.adverbial
                            || !before.phrases.is_empty()
                            || !before.times.is_empty());
                    return self.clause_object(verb, led, at, marks);
                }
                if self.has(verb, Property::TakesVerb) {
                    return Err(GaveUp::VerbObject);
                }
            }
            let lasted = lasted || self.complement(verb, at, marks)?;
            aspects(at);
            if self.class(*at) == Class::Preposition {
                self.resulting(*at)?;
                marks.push(modifier(Role::Complement)(*at));
                *at += 1;
                aspects(at);
            }
            let object = self.objects(verb, at, lasted, marks)?;
            aspects(at);
            if object
                && !self.has(verb, Property::DoubleObject)
                && !self.has(verb, Property::TakesTime)
                && let Some((end, _)) = self.how_long(*at)
                && self.ends(end)
            {
                marks.extend((*at..end).map(modifier(Role::Complement)));
                *at = end;
                aspects(at);
            }
            if self.cut && object && self.has(verb, Property::TakesVerb) {
                return Err(GaveUp::VerbObject);
            }
            if object && self.is_split_direction(verb, *at) {
                marks.push(modifier(Role::Complement)(*at));
                *at += 1;
                aspects(at);
            }
            if !self.goes_on(verb, object, at, marks)? {
                return Ok(());
            }
        }
    }

    /// Whether another verb follows the predicate at `verb` in a row, from
    /// `at`: marks its adverbials and moves there. `object` says whether
    /// the predicate has an object.
    fn goes_on(
        &self,
        verb: usize,
        object: bool,
        at: &mut usize,
        marks: &mut Vec<Mark>,
    ) -> Result<bool, GaveUp> {
        let joined = self.class(*at) == Class::List;
        let adverbs = if joined { *at + 1 } else { *at };
        if !joined && self.is_repeated(verb, adverbs) {
            marks.push(modifier(Role::Adverbial)(adverbs));
            *at = adverbs + 1;
            return Ok(true);
        }
        let mut next = adverbs;
        while match self.class(next) {
            Class::Adverb => true,
            Class::Modal => self.predicate_from(next + 1),
            _ => false,
        } {
            next += 1;
        }
        if self.class(next) != Class::Verb {
            return Ok(false);
        }
        if !object && !joined && !self.has(verb, Property::Motion) {
            return Err(GaveUp::TwoVerbs);
        }
        if object && self.is_actor(verb, *at) {
            return Err(GaveUp::LeftOver);
        }
        let said_of = |at| self.class(at) == Class::Modal || self.has(at, Property::Degree);
        if !joined && (adverbs..next).any(said_of) {
            return Err(GaveUp::LeftOver);
        }
        marks.extend((adverbs..next).map(modifier(Role::Adverbial)));
        *at = next;
        Ok(true)
    }

    /// Whether the word at `at` is the second 又 or 越 of a row, the first
    /// standing before the predicate at `first`.
    fn is_repeated(&self, first: usize, at: usize) -> bool {
        let text = |at: usize| self.words.get(at).map_or("", |word| word.text);
        matches!(text(at), "又" | "越")
            && first
                .checked_sub(1)
                .is_some_and(|before| text(before) == text(at))
            && matches!(self.class(at + 1), Class::Adjective | Class::Verb)
    }

    /// Whether nothing but particles is left from `at` on.
    fn ends(&self, at: usize) -> bool {
        (at..self.words.len()).all(|at| matches!(self.class(at), Class::Aspect | Class::Final))
    }

    /// Whether the word at `at` can complete a verb before it: a word of
    /// the lexicon, alone or after 不 (听**不懂**), and 不会 after what one
    /// learns by (学**不会**). Not with another adverb,
    /// nor an adjective after 不: 你来最好 and 你去不好 say how it is that
    /// you come or go.
    fn completes(&self, at: usize) -> bool {
        self.words.get(at).is_some_and(|word| {
            self.lexicon.has(word.text, Property::Complement)
                || (word.text == "不会"
                    && at > 0
                    && matches!(self.words[at - 1].core, "学" | "教" | "练"))
                || (word.text.strip_prefix('不') == Some(word.core)
                    && word.class != Class::Adjective
                    && self.has(at, Property::Complement))
        })
    }

    /// The complement right after a verb: a result or direction word, or
    /// how often or how long. Says whether it is how long.
    fn complement(
        &self,
        verb: usize,
        at: &mut usize,
        marks: &mut Vec<Mark>,
    ) -> Result<bool, GaveUp> {
        if self.words[verb].core == "是" {
            return Ok(false);
        }
        let text = self.words.get(*at).map_or("", |word| word.text);
        let direction = matches!(text, "来" | "去" | "走");
        let adjacent = *at == verb + 1 || text.ends_with(['来', '去']) || text == "起";
        if self.class(verb) == Class::Verb
            && self.completes(*at)
            && adjacent
            && (!direction || self.has(verb, Property::Directed))
        {
            if self.class(*at) == Class::Adjective && self.class(*at + 1) == Class::Noun {
                return Err(GaveUp::Complement);
            }
            marks.push(modifier(Role::Complement)(*at));
            *at += 1;
            while self.class(*at) == Class::Aspect {
                *at += 1;
            }
        }
        let Some((end, lasted)) = self.how_long(*at) else {
            return Ok(false);
        };
        if lasted && self.has(verb, Property::TakesTime) {
            return Err(GaveUp::Complement);
        }
        marks.extend((*at..end).map(modifier(Role::Complement)));
        *at = end;
        Ok(lasted)
    }

    /// Where how often or how long something is done ends, when it begins
    /// at `at` (三次, 两年, 半个小时), and whether it is how long.
    fn how_long(&self, at: usize) -> Option<(usize, bool)> {
        match self.class(at) {
            Class::Quantity(Counts::Times) => Some((at + 1, false)),
            Class::Quantity(Counts::Duration) => Some((at + 1, true)),
            Class::Quantity(Counts::Things)
                if self.has(at + 1, Property::DurationNoun) && !self.noun_from(at + 2) =>
            {
                Some((at + 2, true))
            }
            Class::Numeral
                if self.class(at + 1) == Class::Measure
                    && (self.has(at + 1, Property::Verbal)
                        || self.has(at + 1, Property::Duration)) =>
            {
                Some((at + 2, self.has(at + 1, Property::Duration)))
            }
            _ => None,
        }
    }

    /// Whether the preposition at `at`, right after a verb, is its result
    /// (住在北京, 走到学校, 送给他): 在, 到 or 给 before a noun phrase that
    /// no verb follows. Its noun phrase is then the verb's object.
    fn resulting(&self, at: usize) -> Result<(), GaveUp> {
        if !self.has(at, Property::Resulting) {
            return Err(GaveUp::PrepositionAfterVerb);
        }
        match self.noun_phrase(at + 1)? {
            Some(phrase) if !phrase.time && !self.predicate_from(phrase.end) => Ok(()),
            Some(_) | None => Err(GaveUp::PrepositionAfterVerb),
        }
    }

    /// The pivot after a pivotal verb, from `at`: the noun phrase that is
    /// the verb's object and the next verb's subject (让我们写, 请他来),
    /// with the adverbials of the next verb. Where the next verb is.
    fn pivot(&self, at: usize, marks: &mut Vec<Mark>) -> Result<usize, GaveUp> {
        let Some(pivot) = self.noun_phrase(at)? else {
            return Err(GaveUp::Pivotal);
        };
        if pivot.place || pivot.time {
            return Err(GaveUp::Pivotal);
        }
        let mut next = pivot.end;
        loop {
            next = match self.class(next) {
                Class::Adverb | Class::Time => next + 1,
                Class::Modal if self.predicate_from(next + 1) => next + 1,
                Class::Preposition => match self.noun_phrase(next + 1)? {
                    Some(phrase) if self.predicate_from(phrase.end) => phrase.end,
                    Some(_) | None => return Err(GaveUp::Pivotal),
                },
                _ => break,
            };
        }
        if !matches!(self.class(next), Class::Verb | Class::Adjective) {
            return Err(GaveUp::Pivotal);
        }
        mark_phrase(&pivot, Role::Pivot, marks);
        marks.extend((pivot.end..next).map(modifier(Role::Adverbial)));
        Ok(next)
    }

    /// A verb or a clause from `at` to the end of the clause as the
    /// object of the verb at `verb` (喜欢**看书**, 觉得**他很好**): its words
    /// get their roles as a clause of their own, and the whole of it is
    /// the object. Not inside another such object. `led` says whether
    /// something stands before the verb.
    fn clause_object(
        &self,
        verb: usize,
        led: bool,
        at: &mut usize,
        marks: &mut Vec<Mark>,
    ) -> Result<(), GaveUp> {
        if self.nested {
            return Err(GaveUp::VerbObject);
        }
        let mut end = self.words.len();
        while end > *at && self.class(end - 1) == Class::Final {
            end -= 1;
        }
        let inner = Parser {
            words: &self.words[*at..end],
            lexicon: self.lexicon,
            nested: true,
            cut: self.cut,
            leads: false,
        };
        let found = inner.parse().map_err(|_| GaveUp::VerbObject)?;
        let predicate = found.iter().find(|mark| mark.role == Role::Predicate);
        let subject = found.iter().find(|mark| mark.role == Role::Subject);
        let settled = match (subject, predicate) {
            (Some(subject), Some(predicate)) => {
                self.takes_subject(verb, led, &inner, subject.at.end - 1, predicate.at.start)
            }
            (None, Some(predicate)) => inner.class(predicate.at.start) != Class::Adjective,
            (_, None) => false,
        };
        if !settled {
            return Err(GaveUp::VerbObject);
        }
        let first = found.iter().map(|mark| mark.at.start).min();
        let last = found.iter().map(|mark| mark.at.end).max();
        let (Some(first), Some(last)) = (first, last) else {
            return Err(GaveUp::VerbObject);
        };
        let start = *at;
        marks.extend(found.into_iter().map(|mark| Mark {
            at: start + mark.at.start..start + mark.at.end,
            ..mark
        }));
        marks.push(Mark {
            at: start + first..start + last,
            role: Role::Object,
            kind: Kind::Phrase,
        });
        *at = end;
        Ok(())
    }

    /// Whether the clause `inner` with a subject of its own is the object of
    /// the verb at `verb` (知道**他很忙**), and not said of that verb with
    /// its object (**学习汉语**很有意思). `led` says whether something stands
    /// before the verb; the subject and the predicate are positions in
    /// `inner`.
    fn takes_subject(
        &self,
        verb: usize,
        led: bool,
        inner: &Self,
        subject: usize,
        predicate: usize,
    ) -> bool {
        if self.words[verb].core == "说" && inner.words[subject].text.ends_with(['文', '语', '话'])
        {
            return false;
        }
        if self.has(verb, Property::Opinion) {
            return true;
        }
        let acts = inner.class(predicate) == Class::Verb
            && !inner.is_being(predicate)
            && !(0..predicate).any(|at| inner.class(at) == Class::Modal);
        led && (self.has(verb, Property::TakesClause)
            || (self.has(verb, Property::Watched) && acts))
    }

    /// The adjective at `at` as the predicate, with its complement: 好得很,
    /// 高一点儿, 高多了.
    fn adjective(&self, at: &mut usize, marks: &mut Vec<Mark>) -> Result<(), GaveUp> {
        marks.push(head(*at..*at + 1, Role::Predicate));
        *at += 1;
        while self.class(*at) == Class::Aspect {
            *at += 1;
        }
        if self.class(*at) == Class::Dei {
            self.degree(at, marks)?;
        } else if self.class(*at) == Class::Amount
            || (self.words.get(*at).is_some_and(|word| word.text == "多")
                && self
                    .words
                    .get(*at + 1)
                    .is_some_and(|word| word.text == "了"))
        {
            marks.push(modifier(Role::Complement)(*at));
            *at += 1;
        }
        Ok(())
    }

    /// Whether the noun or pronoun at `at` modifies the one right after it
    /// with no 的: 中国菜; 我家, 你们这儿. `more` says whether modifiers
    /// came before it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only a noun or a pronoun modifies without 的"
    )]
    fn is_bare_modifier(&self, at: usize, more: bool) -> bool {
        let Some(head) = self.words.get(at + 1) else {
            return false;
        };
        let next = self.class(at + 1);
        match self.class(at) {
            Class::Noun => {
                let on_place = head.place && head.text.ends_with(['上', '下']);
                next == Class::Noun
                    && !head.either
                    && !self.words[at].place
                    && !on_place
                    && !self.has(at, Property::Close)
                    && (head.text != "人" || !more)
            }
            Class::Pronoun => {
                matches!(next, Class::Noun | Class::Pronoun) && self.has(at + 1, Property::Close)
            }
            _ => false,
        }
    }

    /// The object or the two objects of the verb at `verb`, from `at`;
    /// `lasted` says whether a complement of how long came before them.
    /// Whether there was one.
    fn objects(
        &self,
        verb: usize,
        at: &mut usize,
        lasted: bool,
        marks: &mut Vec<Mark>,
    ) -> Result<bool, GaveUp> {
        let either = |phrase: &NounPhrase| {
            let heads = phrase.heads.iter();
            heads.clone().any(|head| self.words[head.start].either)
        };
        if self.words[verb].core == "是"
            && let Some(end) = self
                .time(*at)
                .or_else(|| self.how_long(*at).map(|(end, _)| end))
        {
            marks.push(head(*at..end, Role::Object));
            *at = end;
            return Ok(true);
        }
        let Some(object) = self.noun_phrase(*at)? else {
            return Ok(false);
        };
        if lasted {
            return Err(GaveUp::Complement);
        }
        let nowhere = self.has(verb, Property::Motion) && self.is_person(object.heads[0].start);
        let weather = matches!(self.words[verb].core, "下雨" | "下雪" | "刮风");
        if nowhere || weather {
            return Err(GaveUp::LeftOver);
        }
        if object.bare && self.has(verb, Property::DoubleObject) {
            return Err(GaveUp::DoubleObject);
        }
        let ambiguous = self.class(verb) == Class::Modal
            || self.has(verb, Property::Motion)
            || self.has(verb, Property::Pivotal)
            || self.has(verb, Property::DoubleObject)
            || self.is_long_compound(verb, object.heads[0].start)
            || marks
                .last()
                .is_some_and(|mark| mark.role == Role::Complement);
        if either(&object) && ambiguous {
            return Err(GaveUp::VerbOrNoun);
        }
        mark_phrase(&object, Role::Object, marks);
        *at = object.end;
        let Some(second) = self.noun_phrase(*at)? else {
            return Ok(true);
        };
        if !self.has(verb, Property::DoubleObject)
            || either(&second)
            || object.place
            || second.place
            || second.time
        {
            return Err(GaveUp::DoubleObject);
        }
        mark_phrase(&second, Role::Object, marks);
        *at = second.end;
        if self.noun_phrase(*at)?.is_some() {
            return Err(GaveUp::DoubleObject);
        }
        Ok(true)
    }

    /// Whether the word at `at` may be a verb and its object after a verb of
    /// two characters or more, two predicates in a row: 住院做手术.
    fn is_long_compound(&self, verb: usize, at: usize) -> bool {
        let length = |text: &str| text.chars().count();
        self.words[at].either
            && length(self.words[verb].core) > 1
            && length(self.words[at].text) > 2
    }

    /// Whether the noun after 有 or 没有 at `verb` does what the next verb
    /// says (没有人知道), which makes it more than an object. Not of what one
    /// needs to do it (没有时间休息).
    fn is_actor(&self, verb: usize, at: usize) -> bool {
        matches!(self.words[verb].core, "有" | "没有" | "没")
            && at > verb + 1
            && self.class(at - 1) == Class::Noun
            && !self.has(at - 1, Property::Means)
    }

    /// Whether the word at `at` is a pronoun for a person, which is where
    /// no one comes or goes: 他不来我就不去 is two clauses.
    fn is_person(&self, at: usize) -> bool {
        self.class(at) == Class::Pronoun && !self.words[at].text.ends_with(['儿', '里', '家'])
    }

    /// Whether the word at `at`, after the object of `verb`, is the
    /// direction of `verb` and the last word of the clause.
    fn is_split_direction(&self, verb: usize, at: usize) -> bool {
        let Some(word) = self.words.get(at) else {
            return false;
        };
        let direction = match word.text {
            "来" | "去" => {
                let core = self.words[verb].core;
                let compound = core.chars().count() > 1
                    && core.ends_with(['出', '进', '起', '回', '上', '下', '过']);
                compound || self.has(verb, Property::Directed)
            }
            text => text.chars().count() == 2 && text.ends_with(['来', '去']),
        };
        let mut end = at + 1;
        while matches!(self.class(end), Class::Aspect | Class::Final) {
            end += 1;
        }
        direction && self.lexicon.has(word.text, Property::Complement) && end == self.words.len()
    }

    /// The complement after 得, to the end of the clause: 得 itself is
    /// outside it.
    fn degree(&self, at: &mut usize, marks: &mut Vec<Mark>) -> Result<(), GaveUp> {
        *at += 1;
        let start = *at;
        while match self.class(*at) {
            Class::Adverb | Class::Adjective | Class::Amount => true,
            _ => self.has(*at, Property::Complement),
        } {
            *at += 1;
        }
        if *at == start {
            return Err(GaveUp::Complement);
        }
        marks.extend((start..*at).map(modifier(Role::Complement)));
        Ok(())
    }

    /// The roles of what stands before the predicate, now that it is
    /// known; `first` is where the predicate is.
    fn subject(&self, before: Before, first: usize, marks: &mut Vec<Mark>) -> Result<(), GaveUp> {
        let mut times = before.times;
        match before.phrases.as_slice() {
            [] => {
                let word = &self.words[first];
                let adverb = &word.text[..word.text.len() - word.core.len()];
                let about = self.class(first) == Class::Adjective
                    || self.lexicon.has(adverb, Property::Degree)
                    || self.words[first].core == "是"
                    || self.has(first, Property::Exists);
                if !about
                    && !times.is_empty()
                    && matches!(self.words[first].core, "来" | "到" | "过去")
                {
                    return Err(GaveUp::Setting);
                }
                if about && let Some(time) = times.pop() {
                    let last = time.end - 1;
                    marks.extend((time.start..last).map(modifier(Role::Attributive)));
                    marks.push(head(last..time.end, Role::Subject));
                }
            }
            [subject] => {
                let after = self.words.get(first + 1).map(|word| word.text);
                let there = self.has(first, Property::Exists)
                    || self.is_being(first)
                    || after == Some("着")
                    || self.words[first].text.ends_with('着')
                    || (after == Some("了") && self.noun_phrase(first + 2)?.is_some());
                if subject.place && self.class(first) == Class::Verb && !there {
                    return Err(GaveUp::Setting);
                }
                mark_phrase(subject, Role::Subject, marks);
            }
            [place, subject] if place.place && !subject.place => {
                let all = place.heads.iter().cloned().flatten();
                let all = all.chain(place.modifiers.iter().copied());
                marks.extend(all.map(modifier(Role::Adverbial)));
                mark_phrase(subject, Role::Subject, marks);
            }
            _ => return Err(GaveUp::Topic),
        }
        let times = times.into_iter().flatten();
        marks.extend(times.map(modifier(Role::Adverbial)));
        Ok(())
    }
}

fn head(at: Range<usize>, role: Role) -> Mark {
    Mark {
        at,
        role,
        kind: Kind::Head,
    }
}

/// Marks one word as part of a modifier.
fn modifier(role: Role) -> impl Fn(usize) -> Mark {
    move |at| Mark {
        at: at..at + 1,
        role,
        kind: Kind::Modifier,
    }
}

/// The heads of a noun phrase get the role, its modifiers are
/// attributive.
fn mark_phrase(phrase: &NounPhrase, role: Role, marks: &mut Vec<Mark>) {
    marks.extend(
        phrase
            .modifiers
            .iter()
            .copied()
            .map(modifier(Role::Attributive)),
    );
    marks.extend(phrase.heads.iter().cloned().map(|at| head(at, role)));
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};
    use std::fmt::Write as _;

    use super::*;

    const ROLES: [(Role, char); 7] = [
        (Role::Subject, '主'),
        (Role::Predicate, '谓'),
        (Role::Object, '宾'),
        (Role::Attributive, '定'),
        (Role::Adverbial, '状'),
        (Role::Complement, '补'),
        (Role::Pivot, '兼'),
    ];

    /// jieba's tokens of a sentence.
    fn cut<'a>(jieba: &Jieba, sentence: &'a str) -> Vec<&'a str> {
        let tokens = jieba.cut(sentence, true);
        tokens.into_iter().map(|token| token.word).collect()
    }

    /// The analysis of tokens as a line of the golden files:
    /// `我/定 的/定 朋友/主 买/谓 了 一[本]/定 书/宾 。`, a phrase in braces
    /// with its role after them: `我/主 喜欢/谓 {看/谓 书/宾}/宾`.
    fn written(tokens: &[&str], analysis: &Analysis) -> String {
        let name = |role: Role| ROLES.iter().find(|(r, _)| *r == role).unwrap().1;
        let mut line = String::new();
        for (at, token) in tokens.iter().enumerate() {
            if at > 0 {
                line.push(' ');
            }
            if analysis
                .phrases
                .iter()
                .any(|phrase| phrase.tokens.start == at)
            {
                line.push('{');
            }
            match &analysis.measures[at] {
                Some(measure) => {
                    for (index, c) in token.chars().enumerate() {
                        if index == measure.start {
                            line.push('[');
                        }
                        line.push(c);
                        if index + 1 == measure.end {
                            line.push(']');
                        }
                    }
                }
                None => line.push_str(token),
            }
            if let Some(group) = analysis.roles.iter().find(|g| g.tokens.contains(&at)) {
                write!(line, "/{}", name(group.role)).unwrap();
            }
            if let Some(phrase) = analysis.phrases.iter().find(|p| p.tokens.end == at + 1) {
                write!(line, "}}/{}", name(phrase.role)).unwrap();
            }
        }
        line
    }

    /// A golden line without its marks: the tokens.
    fn tokens(line: &str) -> Vec<String> {
        line.split(' ')
            .map(|token| {
                let text = token.split('/').next().unwrap();
                text.replace(['[', ']', '{', '}'], "")
            })
            .collect()
    }

    /// The lines of a golden file the analysis writes otherwise, each
    /// with what it writes.
    fn differing(file: &str) -> Vec<String> {
        let jieba = Jieba::new();
        let mut differing = Vec::new();
        for line in file.lines() {
            let tokens = tokens(line);
            let tokens: Vec<&str> = tokens.iter().map(String::as_str).collect();
            let found = written(&tokens, &analyze(&tokens, &jieba));
            if found != line {
                differing.push(format!("\n  wanted {line}\n  found  {found}"));
            }
        }
        differing
    }

    #[test]
    fn golden_sentences_get_their_roles_and_measure_words() {
        let differing = differing(include_str!("roles.golden"));
        assert!(differing.is_empty(), "{}", differing.concat());
    }

    #[test]
    fn what_the_rules_do_not_settle_stays_unmarked() {
        let file = include_str!("roles.unmarked");
        assert!(!file.contains('/'), "a role in the must-stay-unmarked file");
        let differing = differing(file);
        assert!(differing.is_empty(), "{}", differing.concat());
    }

    #[test]
    fn role_groups_are_in_order_and_modifiers_in_a_row_are_one() {
        let jieba = Jieba::new();
        let tokens = [
            "我", "的", "朋友", "昨天", "买", "了", "一本", "新", "书", "。",
        ];
        let analysis = analyze(&tokens, &jieba);
        let groups: Vec<(Role, Range<usize>)> = analysis
            .roles
            .iter()
            .map(|group| (group.role, group.tokens.clone()))
            .collect();
        assert_eq!(
            groups,
            [
                (Role::Attributive, 0..2),
                (Role::Subject, 2..3),
                (Role::Adverbial, 3..4),
                (Role::Predicate, 4..5),
                (Role::Attributive, 6..8),
                (Role::Object, 8..9),
            ]
        );
        assert_eq!(analysis.measures[6], Some(1..2), "the 本 of 一本");
        assert_eq!(analysis.clauses, [Ok(())]);
    }

    /// Not a failure: the golden files fix their tokens, and a caller may
    /// cut otherwise than jieba. A line jieba cuts otherwise wants adding
    /// with jieba's tokens too.
    #[test]
    fn golden_lines_jieba_alone_cuts_otherwise_are_listed() {
        let jieba = Jieba::new();
        let files = [include_str!("roles.golden"), include_str!("roles.unmarked")];
        for line in files.iter().flat_map(|file| file.lines()) {
            let tokens = tokens(line);
            let text = tokens.concat();
            let cut = cut(&jieba, &text);
            if cut != tokens {
                println!("{}\n  jieba: {}", tokens.join(" "), cut.join(" "));
            }
        }
    }

    /// Not a check, a tool for writing rules: every line of the file
    /// `SENTENCE_ROLES` names as a golden line, how each clause went and
    /// jieba's tag of each token, then the clauses counted by how they went.
    /// A line with spaces is taken as tokens, any other is cut by jieba.
    #[test]
    #[ignore = "a tool: SENTENCE_ROLES=<file>, with --no-capture"]
    fn the_lines_of_a_file_are_written_as_golden_lines() {
        let jieba = Jieba::new();
        let file = std::env::var("SENTENCE_ROLES").unwrap();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for line in std::fs::read_to_string(file).unwrap().lines() {
            let line = line.trim();
            let owned = tokens(line);
            let tokens: Vec<&str> = if line.contains(' ') {
                owned.iter().map(String::as_str).collect()
            } else {
                cut(&jieba, line)
            };
            let analysis = analyze(&tokens, &jieba);
            let outcomes: Vec<String> = analysis
                .clauses
                .iter()
                .map(|clause| match clause {
                    Ok(()) => "ok".to_owned(),
                    Err(gave_up) => format!("{gave_up:?}"),
                })
                .collect();
            for outcome in &outcomes {
                *counts.entry(outcome.clone()).or_default() += 1;
            }
            let tags: Vec<String> = tokens
                .iter()
                .map(|token| format!("{token}:{}", tag_of(&jieba, token).unwrap_or_default()))
                .collect();
            println!(
                "{}\t{}\t{}",
                written(&tokens, &analysis),
                outcomes.join(" "),
                tags.join(" ")
            );
        }
        println!("{} clauses: {counts:?}", counts.values().sum::<usize>());
    }

    #[test]
    fn the_lexicon_knows_its_sections_and_has_no_word_twice() {
        let mut classed = HashSet::new();
        let mut within = HashSet::new();
        for (section, word) in entries(include_str!("roles.lexicon")) {
            let section_kind = Section::named(section);
            assert!(section_kind.is_some(), "unknown section [{section}]");
            assert!(
                within.insert((section, word)),
                "{word} twice in [{section}]"
            );
            if let Some(Section::Class(_)) = section_kind {
                assert!(classed.insert(word), "{word} has two classes");
            }
        }
    }

    #[test]
    fn every_word_of_the_lexicon_is_one_token_to_jieba() {
        let jieba = Jieba::new();
        let mut cut_up = Vec::new();
        for (section, word) in entries(include_str!("roles.lexicon")) {
            if section != "phrase" && cut(&jieba, word) != [word] {
                cut_up.push(format!("{word} [{section}]"));
            }
        }
        assert!(cut_up.is_empty(), "{}", cut_up.join(", "));
    }
}
