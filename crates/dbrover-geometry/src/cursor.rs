//! Reading numbers from a value's bytes, in either byte order, without ever reading past its
//! end or trusting a count it gives.

/// The order a value's numbers are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Big,
    Little,
}

impl Order {
    /// WKB's byte order flag: 0 is big-endian, 1 little-endian.
    pub(crate) fn from_flag(flag: u8) -> Option<Self> {
        match flag {
            0 => Some(Self::Big),
            1 => Some(Self::Little),
            _ => None,
        }
    }
}

/// Why a value isn't the form being read. Readers try forms in turn, so the reason isn't
/// shown: a value that no form reads is shown as bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NotThisForm;

pub(crate) type Read<T> = Result<T, NotThisForm>;

/// How deep collections may be nested: the limit the `wkt` crate has for WKT, so a geometry is
/// read or not whatever its form. The readers, and everything that walks a
/// [`Geometry`](crate::Geometry), call themselves for each level, so without a limit a small
/// value could use up the stack, which ends the program.
pub(crate) const MAX_DEPTH: usize = 128;

/// A position in a value's bytes.
pub(crate) struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
    depth: usize,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            at: 0,
            depth: 0,
        }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    /// Whether every byte was read: a form is only taken if it reads a value to its exact end.
    pub(crate) fn at_end(&self) -> bool {
        self.at == self.bytes.len()
    }

    pub(crate) fn take(&mut self, count: usize) -> Read<&'a [u8]> {
        let end = self.at.checked_add(count).ok_or(NotThisForm)?;
        let taken = self.bytes.get(self.at..end).ok_or(NotThisForm)?;
        self.at = end;
        Ok(taken)
    }

    pub(crate) fn u8(&mut self) -> Read<u8> {
        Ok(self.take(1)?[0])
    }

    pub(crate) fn u32(&mut self, order: Order) -> Read<u32> {
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| NotThisForm)?;
        Ok(match order {
            Order::Big => u32::from_be_bytes(bytes),
            Order::Little => u32::from_le_bytes(bytes),
        })
    }

    pub(crate) fn i32(&mut self, order: Order) -> Read<i32> {
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| NotThisForm)?;
        Ok(match order {
            Order::Big => i32::from_be_bytes(bytes),
            Order::Little => i32::from_le_bytes(bytes),
        })
    }

    pub(crate) fn f64(&mut self, order: Order) -> Read<f64> {
        let bytes: [u8; 8] = self.take(8)?.try_into().map_err(|_| NotThisForm)?;
        Ok(match order {
            Order::Big => f64::from_be_bytes(bytes),
            Order::Little => f64::from_le_bytes(bytes),
        })
    }

    /// Reads with `read` what is nested in the geometry being read, refused past [`MAX_DEPTH`].
    pub(crate) fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        if self.depth == MAX_DEPTH {
            return Err(NotThisForm);
        }
        self.depth += 1;
        let nested = read(self);
        self.depth -= 1;
        nested
    }

    /// A count of items of at least `item_bytes` each, refused if the bytes left can't hold
    /// them: a corrupted count never makes a reader allocate more than the value's size.
    pub(crate) fn count(&mut self, order: Order, item_bytes: usize) -> Read<usize> {
        let count = usize::try_from(self.u32(order)?).map_err(|_| NotThisForm)?;
        let needed = count.checked_mul(item_bytes.max(1)).ok_or(NotThisForm)?;
        if needed > self.remaining() {
            return Err(NotThisForm);
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_in_either_order_and_never_past_the_end() {
        let mut cursor = Cursor::new(&[0, 0, 0, 2, 2, 0, 0, 0, 9]);
        assert_eq!(cursor.u32(Order::Big), Ok(2));
        assert_eq!(cursor.u32(Order::Little), Ok(2));
        assert!(!cursor.at_end());
        assert_eq!(cursor.u32(Order::Little), Err(NotThisForm));
        assert_eq!(cursor.u8(), Ok(9));
        assert!(cursor.at_end());
    }

    #[test]
    fn refuses_a_count_the_bytes_cant_hold() {
        let mut cursor = Cursor::new(&[0xff, 0xff, 0xff, 0x7f, 0, 0]);
        assert_eq!(cursor.count(Order::Little, 16), Err(NotThisForm));
    }
}
