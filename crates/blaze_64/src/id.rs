/// A versioned Id.
/// This is used to identify resources used by processes and the kernel, such as processes
/// themselves, open files, Etc.
/// Versioning is implemented so resources can be efficiently indexed.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Id(u16, u16);

impl Id {
    pub const fn new(number: u16) -> Self {
        Self(number, 0)
    }

    pub fn index(&self) -> u16 {
        self.0
    }

    pub fn version(&self) -> u16 {
        self.1
    }

    pub fn increment_version(&mut self) {
        // Wraps around to prevent panicing
        self.1 = self.1.wrapping_add(1)
    }

    pub fn as_i32(&self) -> i32 {
        self.index() as i32 | (self.version() as i32) << 16
    }

    pub fn from_i32(number: i32) -> Self {
        Self(number as u16, (number >> 16) as u16)
    }
}

/// An IdStore is used to associate data with versioned Ids.
/// Ids always start at 1, so that 0 can represent a universally invalid id.
pub struct IdStore<T> {
    /// Dense Mapping of ids back to the array of live ids
    dense_array: Vec<(usize, Option<T>)>,
    /// The array of live and dead ids
    ids: Vec<Id>,
    /// How many live ids there are.
    /// This is also the index of the first dead id.
    live_count: usize,
    /// The next id number to be created when there are no more ids to recycle
    next_id: u16,
}

impl<T> IdStore<T> {
    pub fn new() -> Self {
        Self {
            dense_array: Vec::with_capacity(32),
            ids: Vec::with_capacity(32),
            live_count: 0,
            next_id: 0,
        }
    }

    /// Associates an item with a new id.
    pub fn new_id(&mut self, item: T) -> Id {
        if self.live_count == self.ids.len() {
            self.make_new_id(item)
        } else {
            // Recycle id
            let id = &mut self.ids[self.live_count];
            id.increment_version();
            self.dense_array[id.index() as usize - 1] = (self.live_count, Some(item));
            self.live_count += 1;
            *id
        }
    }

    fn make_new_id(&mut self, item: T) -> Id {
        self.next_id += 1;
        let id = Id::new(self.next_id);
        self.ids.push(id);
        self.dense_array.push((self.ids.len() - 1, Some(item)));
        self.live_count += 1;
        id
    }

    /// Gets the data associated with this Id.
    pub fn data(&self, id: Id) -> Option<&T> {
        self.dense_array
            .get(Self::slot(id)?)
            .and_then(|i| i.1.as_ref())
    }

    /// Mutably gets the data associated with this Id.
    pub fn data_mut(&mut self, id: Id) -> Option<&mut T> {
        self.dense_array
            .get_mut(Self::slot(id)?)
            .and_then(|i| i.1.as_mut())
    }

    /// Iterates over the data of every live id.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.dense_array.iter_mut().filter_map(|i| i.1.as_mut())
    }

    /// Position of `id` in the dense array. `None` for the invalid id 0.
    fn slot(id: Id) -> Option<usize> {
        (id.index() as usize).checked_sub(1)
    }

    fn get_dense_index(&self, id: Id) -> Option<usize> {
        self.dense_array.get(Self::slot(id)?).map(|i| i.0)
    }

    fn set_dense_index(&mut self, id: Id, index: usize) {
        self.dense_array.get_mut(id.index() as usize - 1).unwrap().0 = index;
    }

    /// Checks if the id is still valid.
    /// An id is invalid if it is deleted, not yet created, or has a different version number.
    pub fn id_is_valid(&self, id: Id) -> bool {
        let Some(index) = self.get_dense_index(id) else {
            return false;
        };

        if self.live_count <= index {
            return false;
        }

        id == self.ids[index]
    }

    fn delete_data(&mut self, id: Id) {
        if let Some(pair) = self.dense_array.get_mut(id.index() as usize - 1) {
            pair.1 = None;
        }
    }

    /// Attempts to delete the given id.
    /// Returns false if the id is not valid.
    pub fn delete_id(&mut self, id: Id) -> bool {
        if !self.id_is_valid(id) {
            return false;
        }

        self.delete_data(id);
        let index = self.get_dense_index(id).unwrap();
        let last_live_index = self.live_count - 1;

        self.ids.swap(index, last_live_index);
        self.live_count -= 1;

        self.set_dense_index(id, last_live_index);
        self.set_dense_index(self.ids[index], index);

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_agree_and_id_zero_misses() {
        let mut store = IdStore::new();
        let first = store.new_id('a');
        let second = store.new_id('b');

        assert_eq!(store.data(first), Some(&'a'));
        assert_eq!(store.data(second), Some(&'b'));
        assert_eq!(store.data_mut(second), Some(&mut 'b'));
        assert_eq!(store.data(Id::default()), None);
        assert_eq!(store.data_mut(Id::default()), None);
        assert!(!store.id_is_valid(Id::default()));
    }

    #[test]
    fn deleted_ids_are_invalid() {
        let mut store = IdStore::new();
        let first = store.new_id('a');
        let second = store.new_id('b');

        assert!(store.delete_id(first));
        assert!(!store.id_is_valid(first));
        assert!(!store.delete_id(first));
        assert!(store.id_is_valid(second));
        assert_eq!(store.iter_mut().collect::<Vec<_>>(), [&mut 'b']);

        assert!(store.delete_id(second));
        assert!(!store.id_is_valid(second));
    }
}
