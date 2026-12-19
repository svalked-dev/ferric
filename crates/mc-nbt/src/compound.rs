//! Compound-тег NBT: упорядоченный список пар имя → тег.

use crate::Nbt;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Compound {
    entries: Vec<(String, Nbt)>,
}

impl Compound {
    pub fn new() -> Self { Self { entries: Vec::new() } }

    pub fn from_entries(entries: Vec<(String, Nbt)>) -> Self { Self { entries } }

    pub fn insert(&mut self, name: impl Into<String>, value: Nbt) -> Option<Nbt> {
        let name = name.into();
        if let Some((_, old)) = self.entries.iter_mut().find(|(k, _)| *k == name) {
            return Some(std::mem::replace(old, value));
        }
        self.entries.push((name, value));
        None
    }

    pub fn get(&self, name: &str) -> Option<&Nbt> {
        self.entries.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Nbt> {
        self.entries.iter_mut().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    pub fn remove(&mut self, name: &str) -> Option<Nbt> {
        self.entries.iter().position(|(k, _)| k == name).map(|i| self.entries.remove(i).1)
    }

    pub fn contains_key(&self, name: &str) -> bool { self.get(name).is_some() }
    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Nbt)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
    pub fn into_entries(self) -> Vec<(String, Nbt)> { self.entries }
}
