//! A value as the plain model keeps it: a tree, `data` 5's edits of it, and
//! what `shape-rule` refuses of a field write.

use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use super::shapes::{self, Step, Value};
use crate::num::{ix64, len64};
use crate::words::{Key, Val, ABSENT_PATH, BAD_SHAPE, SPARSE_HOLE};

/// A value as a tree. Object fields keep the order they were written in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tree {
    Null,
    Undefined,
    False,
    True,
    Int(i64),
    Text(Vec<u8>),
    Object(Vec<(Vec<u8>, Tree)>),
    /// A `Uint8Array`.
    Bytes(Vec<u8>),
    /// An array (V5-59).
    Array(Vec<Tree>),
}

/// The item a step names in an array, as JavaScript reads an index: a
/// plain run of digits, with no 0 in front but `0` itself.
fn item_index(step: &[u8]) -> Option<u64> {
    let plain = match step {
        [] => false,
        [b'0'] => true,
        [first, ..] => *first != b'0' && step.iter().all(u8::is_ascii_digit),
    };
    if !plain {
        return None;
    }
    core::str::from_utf8(step).ok()?.parse().ok()
}

impl Tree {
    /// The same value by JavaScript's `Object.is`: a primitive equal to a
    /// primitive. Two objects never are, nor two bytes.
    pub fn same(&self, other: &Tree) -> bool {
        !matches!(self, Tree::Object(_) | Tree::Bytes(_) | Tree::Array(_)) && self == other
    }

    /// Whether a field write at `path` steps below bytes by a name that is
    /// not an index or `length`, which `wire`'s edits refuse (`shape-rule.3`).
    pub fn below_bytes(&self, path: &[Vec<u8>]) -> bool {
        let Some((step, rest)) = path.split_first() else { return false };
        match self {
            Tree::Bytes(_) => step != b"length" && item_index(step).is_none(),
            _ => self.child(step).is_some_and(|t| t.below_bytes(rest)),
        }
    }

    /// What an object or an array holds at `step`.
    fn child(&self, step: &[u8]) -> Option<&Tree> {
        match self {
            Tree::Object(fs) => fs.iter().find(|(k, _)| k == step).map(|(_, v)| v),
            Tree::Array(items) => items.get(ix64(item_index(step)?)),
            _ => None,
        }
    }

    /// What `shape-rule.1` and `.2` refuse of a field write at `path`, or with
    /// `remove` a field remove, on this value, the row's at the log end
    /// (V5-59; the kernel's design 2.5): the first parent that refuses
    /// decides. A text, a number or null refuses a write, `bad-shape`. An
    /// array takes an index inside it (its item read next) and, for a
    /// write, one at its length (an append, nothing below); any other step
    /// refuses a write, `bad-shape`, and a remove's last step that is an
    /// item of it or its `length` is `sparse-hole`. One of some bytes, or
    /// their `length`, is a number, so a write below it is `bad-shape`.
    /// A boolean gives way to a clean `{}`. A parent that is absent or
    /// `undefined` refuses a write, `absent-path`. A remove past any of
    /// these changes nothing.
    pub fn shape(&self, path: &[Vec<u8>], remove: bool) -> Option<u8> {
        let gone = |last: bool| (!remove && !last).then_some(ABSENT_PATH);
        let mut cur = self;
        for (n, step) in path.iter().enumerate() {
            let last = n + 1 == path.len();
            cur = match cur {
                Tree::Object(_) => match cur.child(step) {
                    Some(below) => below,
                    None => return gone(last),
                },
                Tree::Null | Tree::Int(_) | Tree::Text(_) => return (!remove).then_some(BAD_SHAPE),
                Tree::Array(items) => match item_index(step) {
                    Some(i) if i < len64(items) && remove && last => return Some(SPARSE_HOLE),
                    Some(i) if i < len64(items) => &items[ix64(i)],
                    Some(i) if i == len64(items) && !remove => return gone(last),
                    _ if remove => return (last && step == b"length").then_some(SPARSE_HOLE),
                    _ => return Some(BAD_SHAPE),
                },
                Tree::Bytes(b) => {
                    let number = step == b"length" || item_index(step).is_some_and(|i| i < len64(b));
                    let past = !number && item_index(step).is_some();
                    return if past { gone(last) } else { (number && !last && !remove).then_some(BAD_SHAPE) };
                }
                Tree::Undefined => return gone(false),
                Tree::False | Tree::True => return gone(last),
            };
        }
        None
    }
}

/// An ask's value as a tree.
pub fn tree_of(v: &Val) -> Tree {
    match v {
        Val::Null => Tree::Null,
        Val::Undef => Tree::Undefined,
        Val::Bool(false) => Tree::False,
        Val::Bool(true) => Tree::True,
        Val::Int(i) => Tree::Int(i64::from(*i)),
        Val::Text(s) => Tree::Text(s.clone()),
        Val::Bytes(b) => Tree::Bytes(b.clone()),
        Val::Array(items) => Tree::Array(items.iter().map(tree_of).collect()),
        Val::Obj(fs) => Tree::Object(fs.iter().map(|(k, v)| (k.clone(), tree_of(v))).collect()),
    }
}

/// The value at a path, or none when a step is missing or goes through
/// something that holds nothing by its name (`data` 5's `leafAt`). Bytes
/// hold a number at each index and at `length`.
pub fn read_at(t: &Tree, path: &[Vec<u8>]) -> Option<Tree> {
    let Some((step, rest)) = path.split_first() else { return Some(t.clone()) };
    if let Tree::Bytes(b) = t {
        let all = (step == b"length").then_some(len64(b));
        let n = all.or_else(|| b.get(ix64(item_index(step)?)).map(|n| u64::from(*n)))?;
        return read_at(&Tree::Int(i64::try_from(n).ok()?), rest);
    }
    read_at(t.child(step)?, rest)
}

/// Bytes as the object an edit below them leaves: their numbers, under `0`,
/// `1` and on.
fn spread(b: &[u8]) -> Tree {
    Tree::Object((0u64..).zip(b).map(|(i, n)| (i.to_string().into_bytes(), Tree::Int(i64::from(*n)))).collect())
}

/// `data` 5's field write: no change when the leaf is already the same
/// value; else an index inside an array sets its item and one at its
/// length appends, the array kept (V5-59); bytes spread into an object;
/// every other parent that is not an object becomes `{}`, and a new field
/// goes last.
pub fn write_at(t: &mut Tree, path: &[Vec<u8>], value: Tree) {
    if !read_at(t, path).unwrap_or(Tree::Undefined).same(&value) {
        put_at(t, path, value);
    }
}

/// Puts `value` at `path` below `cur`, a step at a time: an array keeps
/// an index inside it or at its length, bytes spread, and any other parent
/// that is not an object becomes `{}`.
fn put_at(cur: &mut Tree, path: &[Vec<u8>], value: Tree) {
    let Some((step, rest)) = path.split_first() else {
        *cur = value;
        return;
    };
    let kept = match cur {
        Tree::Array(items) => item_index(step).filter(|&i| i <= len64(items)),
        _ => None,
    };
    if let (Some(i), Tree::Array(items)) = (kept, &mut *cur) {
        if i == len64(items) {
            items.push(Tree::Undefined);
        }
        put_at(&mut items[ix64(i)], rest, value);
        return;
    }
    match cur {
        Tree::Object(_) => {}
        Tree::Bytes(b) => *cur = spread(b),
        _ => *cur = Tree::Object(Vec::new()),
    }
    let Tree::Object(fs) = cur else { unreachable!("made an object above") };
    let at = match fs.iter().position(|(k, _)| k == step) {
        Some(i) => i,
        None => {
            fs.push((step.clone(), Tree::Undefined));
            fs.len() - 1
        }
    };
    put_at(&mut fs[at].1, rest, value);
}

/// `data` 5's field remove: nothing when a parent is missing or neither
/// an object nor an array that holds the item, when the field is
/// missing, or when it holds `undefined`. An array a remove goes through
/// is kept; its own item, which the judge refuses, is never removed. One
/// of some bytes removed spreads the others.
pub fn remove_at(t: &mut Tree, path: &[Vec<u8>]) {
    let Some((last, parents)) = path.split_last() else { return };
    let mut cur = t;
    for step in parents {
        cur = match cur {
            Tree::Object(fs) => {
                let Some(i) = fs.iter().position(|(k, _)| k == step) else { return };
                &mut fs[i].1
            }
            Tree::Array(items) => {
                let Some(i) = item_index(step).filter(|&i| i < len64(items)) else { return };
                &mut items[ix64(i)]
            }
            _ => return,
        };
    }
    if let Tree::Bytes(b) = cur {
        if item_index(last).is_some_and(|i| i < len64(b)) {
            *cur = spread(b);
        }
    }
    let Tree::Object(fs) = cur else { return };
    if let Some(i) = fs.iter().position(|(k, _)| k == last) {
        if fs[i].1 != Tree::Undefined {
            fs.remove(i);
        }
    }
}

/// A key as its steps.
pub fn steps_of(k: &Key) -> Vec<Vec<u8>> {
    let mut s = vec![k.partition.clone()];
    if let Some(r) = &k.row {
        s.push(r.clone());
    }
    s
}

/// A key's steps as SHAPES's text steps.
pub fn steps_out(key: &[Vec<u8>]) -> Vec<Step> {
    key.iter().map(|s| Step::Text(s.clone())).collect()
}

/// A key's bytes as this model shows a row's key: SHAPES's row-key list
/// (5.1 field 2), the bytes a record holds.
pub fn key_out(key: &[Vec<u8>]) -> Vec<u8> {
    let mut k = Vec::new();
    shapes::put_steps(&mut k, &steps_out(key));
    k
}

pub fn value_out(t: &Tree) -> Vec<u8> {
    let mut v = Vec::new();
    shapes::put_value(&mut v, &shapes_value(t));
    v
}

pub fn shapes_value(t: &Tree) -> Value {
    match t {
        Tree::Null => Value::Null,
        Tree::Undefined => Value::Undefined,
        Tree::False => Value::Bool(false),
        Tree::True => Value::Bool(true),
        Tree::Int(i) => Value::Int(i32::try_from(*i).expect("plain: an int past 32 bits has no SHAPES form")),
        Tree::Text(s) => Value::Text(s.clone()),
        Tree::Bytes(b) => Value::Bytes(b.clone()),
        Tree::Array(items) => Value::Array(items.iter().map(shapes_value).collect()),
        Tree::Object(fs) => Value::Object(fs.iter().map(|(k, v)| (k.clone(), shapes_value(v))).collect()),
    }
}

pub fn tree_from(v: Value) -> Tree {
    match v {
        Value::Null => Tree::Null,
        Value::Undefined => Tree::Undefined,
        Value::Bool(false) => Tree::False,
        Value::Bool(true) => Tree::True,
        Value::Int(i) => Tree::Int(i64::from(i)),
        Value::Text(s) => Tree::Text(s),
        Value::Bytes(b) => Tree::Bytes(b),
        Value::Array(items) => Tree::Array(items.into_iter().map(tree_from).collect()),
        Value::Object(fs) => Tree::Object(fs.into_iter().map(|(k, v)| (k, tree_from(v))).collect()),
        Value::Float(_) => {
            panic!("plain: a SHAPES value kind that is not in the model")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(fs: &[(&str, Tree)]) -> Tree {
        Tree::Object(fs.iter().map(|(k, v)| (k.as_bytes().to_vec(), v.clone())).collect())
    }

    fn p(s: &[&str]) -> Vec<Vec<u8>> {
        s.iter().map(|x| x.as_bytes().to_vec()).collect()
    }

    #[test]
    fn the_laws_on_a_tree() {
        let mut t = obj(&[("g", Tree::Int(1))]);
        write_at(&mut t, &p(&["f"]), Tree::Undefined);
        assert_eq!(t, obj(&[("g", Tree::Int(1))]), "undefined to a missing field");
        write_at(&mut t, &p(&["f", "u"]), Tree::Int(2));
        assert_eq!(t, obj(&[("g", Tree::Int(1)), ("f", obj(&[("u", Tree::Int(2))]))]));
        write_at(&mut t, &p(&["g", "u"]), Tree::Null);
        assert_eq!(t, obj(&[("g", obj(&[("u", Tree::Null)])), ("f", obj(&[("u", Tree::Int(2))]))]));
        let mut u = obj(&[("f", Tree::Undefined)]);
        remove_at(&mut u, &p(&["f"]));
        assert_eq!(u, obj(&[("f", Tree::Undefined)]), "a field that holds undefined");
        remove_at(&mut t, &p(&["f", "u"]));
        assert_eq!(t, obj(&[("g", obj(&[("u", Tree::Null)])), ("f", obj(&[]))]));
    }
}
