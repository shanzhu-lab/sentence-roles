# The rules

`analyze` is a function of the tokens of a sentence alone.
It asks no model and no dictionary but jieba's, and stores nothing.

## Roles

- **The six sentence parts of the Chinese school grammar**:
  subject 主语, predicate 谓语, object 宾语, attributive 定语, adverbial 状语, complement 补语, and besides them the pivot 兼语.
  A token has one role at most.
  Subject, predicate and object are on the head word.
  Its modifiers have roles of their own, and modifiers of one role in a row are one group: (我的)朋友 [昨天] 买了 (一本新)书.
  Particles, conjunctions and punctuation have none.
  的, 地, a localizer and 们 belong to the group before them.
- **A verb or a clause as object** (喜欢看书, 觉得他很好, 知道他去哪儿):
  its words get their roles as a clause of their own, and the whole of it is the object besides,
  a phrase (`Analysis::phrases`) over their groups: 我/主 觉得/谓 {他/主 很/状 好/谓}/宾.
  Only after a verb that takes one (the lexicon's `takes-verb`), not inside another such object,
  and not after a verb that takes a person too (问, 告诉, 答应), where the person asked would read as the subject.
  The object has a subject of its own only after some of these verbs:
  after `opinion` always (觉得他很好), after `takes-clause` when something stands before the verb (我知道他很忙),
  and after `watched` when the subject also does something (我听他唱歌).
  Elsewhere the noun is the verb's own object, and the two are what the sentence is about (学习汉语很有意思).
- **The pivot** (老师让**我们**写汉字):
  after a pivotal verb, the noun phrase that is its object and the next verb's subject, a role of its own.
  Not after 带, 陪 or 送, after which the next verb is as often the first subject's (我带孩子去公园):
  there the two verbs are in a row, and the noun is the first one's object.
- **在, 到 and 给 right after a verb** are its result, a complement, and their noun phrase is its object:
  住/谓 在/补 北京/宾, as the grammar of the HSK has it, like 看完.
- **How long or how often** is a complement right after the verb (住了两年) and after its object (认识他五年了).
- **Comparisons**: what is compared with is adverbial, after 比 (比今天更冷), 没有 (没有哥哥那么高) and 跟…一样 (跟妈妈一样漂亮).
  多 in 便宜多了 is a complement.
- **又…又…** and **越…越…** join two predicates: 又/状 便宜/谓 又/状 好吃/谓.
- **不会** is a complement after 学, 教 and 练 (学不会),
  and 来 or 去 is one after the object of a verb of direction (拿出一张地图来).
- **A prepositional phrase before a comma** is adverbial (除了中文，…, 对我来说，…),
  unless its preposition is a verb too (在, 给, 到).
- **Openers** have no role: 看来, 还好, and before a comma 还有.
  Nor has 没有 where it only asks (你去过上海没有？).
- **A surname** is one with its title, or with 小 or 老: 王/主 老师/主, 小/主 李/主.
- **Two objects** (给他一本书, 问老师一个问题) after a verb of the lexicon's `double-object`, both heads objects.

## Unsure means unmarked

A clause the rules do not settle gets no role at all, and the rule that gave up is named (`GaveUp`).
A wrong mark teaches a mistake, a missing one costs nothing.

These are left unmarked on purpose, each noticed by a rule and held by sentences in `src/roles.unmarked`:
relative clauses and 的 without a noun, a topic before the subject, noun predicates, verb-not-verb questions,
a verb twice (看书看了很久), a verb with its object as the subject (学习汉语很有意思, 你来最好), a verb-object word where a verb may stand (要戴眼镜, 请张开嘴),
a subordinate clause (吹蜡烛之前, 我刚到北京的时候), 一边…一边, 连,
what there is not one of before its verb (一个朋友也没有, 什么都没有), a noun after 有 or 没有 that does what follows (没有人认识他),
a time before 那 (昨天那个客人), a count without its noun (批评了一顿), two clauses without a comma (他不来我就不去), and 的 after two nouns with 和 (爸爸和妈妈的房间).
The lexicon's `means` are what one has to do something, and the object of 有: 没有时间休息.

**Time and place words.**
A time word is adverbial (下午回家), and the subject only before an adjective, 是, 有 or the weather (今天很冷, 星期五下雨).
Before 来 or 到 it is unsure (春天来了 or 明天来).
A place alone before the verb is the subject where something is there or comes (墙上挂着一张地图, 外面下雨了, 这里很漂亮),
and else unsure (路上堵车).
After 是 a time word is the object (明天是星期六), and so is how often or how long (这是第二次).
A date is a time word, whether it is one token or several (2008 年, 八月 十五号), and its 年 is no measure word.

## Word classes

A word's class comes first from the lexicon, `src/roles.lexicon`:
the closed classes, and the verbs, adjectives and nouns jieba tags wrongly.
Any other word has the class of jieba's tag of the token alone.
A token with neither is a noun only when shaped like a name.

Some words have two classes, which their neighbors tell apart:
这样 is an adverb before a verb (这样说) and the predicate at the end (总是这样),
多, 难 and 好 are adverbs in 多大, 很难写 and 很好做,
只有 is a verb after a subject (我们班只有五个女生) and else a conjunction,
没 is a verb before a noun (没时间) and else an adverb,
and a word that is a verb or a noun is the verb where no other word can be the predicate (在医院工作).
The lexicon's `verb-noun` are such words that jieba tags as one of the two (联系, 病).

The rules and the lexicon are written against the built-in dictionary of one version of `jieba-rs`,
so the crate exports the version it uses as `sentence_roles::jieba_rs`.

## Clauses

A sentence is split into clauses at ，；： and before a conjunction that joins clauses.
Each is analyzed alone.

## Measure words

They are marked on their characters inside the token (一**本**, 一**公斤**),
only after a numeral, a demonstrative or 每, and by the lexicon's list, never by jieba's tag.
They need only their neighbors, so they are marked in clauses whose roles are not.

## Tokens

The caller cuts the sentence, with jieba or otherwise.
A token that holds words of two roles leaves its clause unmarked.
One with a noun after its measure word (几本书, 一封信), or with a verb before its numeral (喝一杯), is such a token,
and its measure word is marked all the same.
An adverb joined to its verb or adjective (不去, 多高, 难写) is not: the token has the role of the verb or adjective.
jieba joins some pronouns with their verb (我要, 他来),
so a caller that splits those gets more clauses marked.

## How often they are right

The rules were judged in two rounds, each on sentences they had not seen, written by a language model for HSK 1 to 6.
Another model labeled the same sentences, and where it and the rules differed the sentence was settled by hand.

| Sentences                        | Marked clauses | With a wrong mark |
| -------------------------------- | -------------- | ----------------- |
| First round                      | 134            | 9                 |
| Second round                     | 296            | 22                |
| Second round, without HSK 4 to 6 | 261            | 14                |

Between 37 and 64 % of the clauses of a set for HSK 1 to 3 were marked, and 16 % for HSK 4 to 6.
Most wrong marks come from jieba's tag of a single word.

## The tests

`src/roles.golden` has sentences cut into tokens with their roles, measure words in brackets and phrases in braces:

```
我/定 的/定 朋友/主 昨天/状 买/谓 了 一[本]/定 新/定 书/宾 。
我/主 喜欢/谓 {看/谓 书/宾}/宾 。
```

`src/roles.unmarked` has those that must get none.
A new rule comes with lines in both.

An ignored test writes the sentences of any file as golden lines, with how each clause went and jieba's tags.
A line with spaces is taken as tokens, any other is cut by jieba:

```sh
SENTENCE_ROLES=<file> cargo nextest run --run-ignored only --no-capture
```
