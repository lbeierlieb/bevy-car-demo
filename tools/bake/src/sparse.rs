//! A value per vertex (or cell) of a grid that holds something only in a small part of
//! it: stored in square tiles, each allocated when first written, so the rest costs
//! nothing. Reads where no tile is give the default; writing the default there allocates
//! nothing (`set`), so it reads exactly as a full array would.

/// Tiles are `1 << SHIFT` across.
const SHIFT: usize = 5;
const SIDE: usize = 1 << SHIFT;
const MASK: usize = SIDE - 1;

/// What `set` compares with the default: bit for bit, so a written -0.0 or NaN reads back
/// as written.
pub trait Same: Copy {
    fn same(&self, other: &Self) -> bool;
}

impl Same for f64 {
    fn same(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
}

impl Same for (f64, f64) {
    fn same(&self, other: &Self) -> bool {
        self.0.same(&other.0) && self.1.same(&other.1)
    }
}

impl Same for u32 {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

impl Same for u8 {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

impl Same for bool {
    fn same(&self, other: &Self) -> bool {
        self == other
    }
}

/// `width` × `height` values, row-major (flat index `j * width + i`), `default` where
/// nothing was written.
pub struct Sparse<T> {
    width: usize,
    height: usize,
    tiles_x: usize,
    default: T,
    tiles: Vec<Option<Box<[T]>>>,
}

impl<T: Copy> Sparse<T> {
    pub fn new(width: usize, height: usize, default: T) -> Self {
        let tiles_x = width.div_ceil(SIDE);
        Self {
            width,
            height,
            tiles_x,
            default,
            tiles: (0..tiles_x * height.div_ceil(SIDE)).map(|_| None).collect(),
        }
    }

    fn tile(&self, i: usize, j: usize) -> usize {
        debug_assert!(i < self.width && j < self.height);
        (j >> SHIFT) * self.tiles_x + (i >> SHIFT)
    }

    fn offset(i: usize, j: usize) -> usize {
        ((j & MASK) << SHIFT) | (i & MASK)
    }

    pub fn get(&self, i: usize, j: usize) -> T {
        match &self.tiles[self.tile(i, j)] {
            Some(tile) => tile[Self::offset(i, j)],
            None => self.default,
        }
    }

    /// The value at flat index `v`.
    pub fn at(&self, v: usize) -> T {
        self.get(v % self.width, v / self.width)
    }

    /// The value at `(i, j)` to change, its tile allocated if it has none.
    pub fn slot(&mut self, i: usize, j: usize) -> &mut T {
        let (t, default) = (self.tile(i, j), self.default);
        let tile = self.tiles[t].get_or_insert_with(|| vec![default; SIDE * SIDE].into());
        &mut tile[Self::offset(i, j)]
    }

    /// Whether `(i, j)`'s tile has been allocated (if not, it and its whole tile are the
    /// default).
    pub fn held(&self, i: usize, j: usize) -> bool {
        self.tiles[self.tile(i, j)].is_some()
    }

    /// Calls `f` with every value in an allocated tile, `(i, j, value)` in row-major order
    /// (those elsewhere are the default).
    pub fn each_held(&self, mut f: impl FnMut(usize, usize, T)) {
        for j in 0..self.height {
            for tx in 0..self.tiles_x {
                let Some(tile) = &self.tiles[(j >> SHIFT) * self.tiles_x + tx] else {
                    continue;
                };
                let row = &tile[(j & MASK) << SHIFT..];
                for i in tx * SIDE..((tx + 1) * SIDE).min(self.width) {
                    f(i, j, row[i & MASK]);
                }
            }
        }
    }

    /// The column ranges of the allocated tiles in row `j`, from low to high.
    pub fn held_spans(&self, j: usize) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
        (0..self.tiles_x)
            .filter(move |&tx| self.tiles[(j >> SHIFT) * self.tiles_x + tx].is_some())
            .map(|tx| tx * SIDE..((tx + 1) * SIDE).min(self.width))
    }

    /// The same of the tiles that are allocated or touch one that is (also at a corner):
    /// every place within a tile's width of an allocated tile is in them.
    pub fn near_held_spans(&self, j: usize) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
        let ty = j >> SHIFT;
        let rows = ty.saturating_sub(1)..=(ty + 1).min((self.height - 1) >> SHIFT);
        (0..self.tiles_x)
            .filter(move |&tx| {
                let columns = tx.saturating_sub(1)..=(tx + 1).min(self.tiles_x - 1);
                (rows.clone())
                    .any(|y| (columns.clone()).any(|x| self.tiles[y * self.tiles_x + x].is_some()))
            })
            .map(|tx| tx * SIDE..((tx + 1) * SIDE).min(self.width))
    }
}

impl<T: Same> Sparse<T> {
    /// Sets `(i, j)` to `value`; the default where there's no tile allocates none.
    pub fn set(&mut self, i: usize, j: usize, value: T) {
        if value.same(&self.default) && !self.held(i, j) {
            return;
        }
        *self.slot(i, j) = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_as_a_full_array() {
        let (w, h) = (70, 40);
        let mut sparse = Sparse::new(w, h, f64::NAN);
        let mut full = vec![f64::NAN; w * h];
        for (k, (i, j)) in [(3, 2), (69, 39), (33, 0), (34, 35)]
            .into_iter()
            .enumerate()
        {
            sparse.set(i, j, k as f64 - 0.5);
            full[j * w + i] = k as f64 - 0.5;
        }
        sparse.set(10, 39, f64::NAN);
        sparse.set(0, 0, -0.0);
        full[0] = -0.0;
        for v in 0..w * h {
            assert_eq!(sparse.at(v).to_bits(), full[v].to_bits());
        }
        let mut held = Vec::new();
        sparse.each_held(|i, j, x| held.push((j * w + i, x)));
        assert!(held.windows(2).all(|p| p[0].0 < p[1].0));
        assert!(held.iter().all(|&(v, x)| x.to_bits() == full[v].to_bits()));
        assert!(!sparse.held(10, 39));
    }
}
