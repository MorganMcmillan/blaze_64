use std::cell::UnsafeCell;

// `UnsafeCell` stops the optimizer from assuming that the value can't change behind a `&MutCell`.
pub struct MutCell<T>(UnsafeCell<T>);

impl<T> MutCell<T> {
    pub fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// Mutably borrows inner data for lifetime static. This is used to evade lifetime checking and avoid having
    /// to write `<'a>` all over your code.
    pub fn borrow_static(&self) -> &'static mut T {
        // SAFETY: it's not.
        unsafe { &mut *self.0.get() }
    }

    /// Borrows self for lifetime static. This is used to evade lifetime checking and avoid having
    /// to write `<'a>` all over your code.
    pub fn as_static_ref(&self) -> &'static Self {
        // SAFETY: it's slightly more safe
        unsafe { std::mem::transmute::<&MutCell<T>, &'static MutCell<T>>(self) }
    }
}

unsafe impl<T> Send for MutCell<T> {}
unsafe impl<T> Sync for MutCell<T> {}

impl<T> std::ops::Deref for MutCell<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        // SAFETY: see `borrow_static`
        unsafe { &*self.0.get() }
    }
}
