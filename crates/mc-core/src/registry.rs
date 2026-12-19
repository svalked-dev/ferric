//! Реестр物件 1.12.2: числовой ID ↔ имя. IDs фиксируются при регистрации
//! (как в ванильном Registries 1.12.2), дыры допустимы.

use std::collections::HashMap;

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("имя «{0}» уже зарегистрировано")]
    DuplicateName(String),
    #[error("ID {0} уже занят")]
    DuplicateId(u16),
    #[error("слишком много записей (максимум 65535)")]
    Full,
}

pub type Result<T> = std::result::Result<T, RegistryError>;

#[derive(Debug, Clone)]
pub struct Registry<T> {
    slots: Vec<Option<T>>,
    by_name: HashMap<String, u16>,
    names: HashMap<u16, String>,
}

impl<T> Default for Registry<T> {
    fn default() -> Self { Self { slots: Vec::new(), by_name: HashMap::new(), names: HashMap::new() } }
}

impl<T> Registry<T> {
    pub fn new() -> Self { Self::default() }

    /// Регистрирует объект под конкретным ID (как ваниль/Forge в 1.12.2).
    pub fn register_at(&mut self, id: u16, name: impl Into<String>, value: T) -> Result<u16> {
        let name = name.into();
        if self.by_name.contains_key(&name) { return Err(RegistryError::DuplicateName(name)); }
        while self.slots.len() <= id as usize { self.slots.push(None); }
        if self.slots[id as usize].is_some() { return Err(RegistryError::DuplicateId(id)); }
        self.slots[id as usize] = Some(value);
        self.by_name.insert(name.clone(), id);
        self.names.insert(id, name);
        Ok(id)
    }

    /// Регистрирует в первую свободную ячейку.
    pub fn register(&mut self, name: impl Into<String>, value: T) -> Result<u16> {
        let id = (0..self.slots.len())
            .find(|&i| self.slots[i].is_none())
            .unwrap_or(self.slots.len());
        if id > u16::MAX as usize { return Err(RegistryError::Full); }
        self.register_at(id as u16, name, value)
    }

    pub fn get(&self, id: u16) -> Option<&T> { self.slots.get(id as usize)?.as_ref() }
    pub fn get_mut(&mut self, id: u16) -> Option<&mut T> { self.slots.get_mut(id as usize)?.as_mut() }
    pub fn id_of(&self, name: &str) -> Option<u16> { self.by_name.get(name).copied() }
    pub fn name_of(&self, id: u16) -> Option<&str> { self.names.get(&id).map(String::as_str) }
    pub fn len(&self) -> usize { self.by_name.len() }
    pub fn is_empty(&self) -> bool { self.by_name.is_empty() }
    pub fn max_id(&self) -> u16 {
        self.slots.iter().rposition(Option::is_some).unwrap_or(0) as u16
    }
    pub fn iter(&self) -> impl Iterator<Item = (u16, &T)> {
        self.slots.iter().enumerate().filter_map(|(i, v)| v.as_ref().map(|v| (i as u16, v)))
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (u16, &mut T)> {
        self.slots.iter_mut().enumerate().filter_map(|(i, v)| v.as_mut().map(|v| (i as u16, v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_ids_and_gaps() {
        let mut r = Registry::new();
        r.register_at(5, "stone", 1).unwrap();
        r.register_at(1, "air", 2).unwrap();
        assert_eq!(r.get(5), Some(&1));
        assert_eq!(r.get(0), None);
        assert_eq!(r.id_of("air"), Some(1));
        assert_eq!(r.name_of(5), Some("stone"));
        assert_eq!(r.max_id(), 5);
        assert_eq!(r.iter().count(), 2);
        assert!(matches!(r.register_at(5, "dirt", 3), Err(RegistryError::DuplicateId(_))));
        assert!(matches!(r.register_at(9, "stone", 3), Err(RegistryError::DuplicateName(_))));
    }

    #[test]
    fn auto_register_fills_holes() {
        let mut r = Registry::new();
        r.register_at(2, "two", 2).unwrap();
        assert_eq!(r.register("one", 1).unwrap(), 0);
        assert_eq!(r.register("three", 3).unwrap(), 1);
    }
}
