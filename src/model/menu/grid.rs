//! Paging of the item and stage grids by console mode (N5, Q14 B). The mode is an input: the
//! layout is chosen when the grid opens and stays fixed until it closes (SPEC-core-03 §2.5).
//!
//! * Items (39): docked, one page of 5 columns x 8 rows (39 used, short names); handheld, three
//!   pages of 4 x 4 (16, 16, 7, full names).
//! * Stages (All and the catalog's stages, 116 tiles for the carried catalog of 115): docked, three pages of\n//!   5 x 8 (40, 40, 36, short names); handheld, eight pages of 4 x 4 (seven of 16, one of 4, full names).

/// The console's operation mode when a grid opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleMode {
    Docked,
    Handheld,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridKind {
    Items,
    Stages,
    /// Change Stage: the stage grid without its All tile; A goes to a stage now. Its tile numbers are the stage grid's (stage
    /// `i` of the catalog is tile `i + 1`), so the labels, thumbnails and the stage editor read both grids alike.
    StageChange,
    /// The portrait roster (Player/CPU Character, Character Cycles, Kirby Hats): the approved one-page 13 x 7 grid of the character
    /// select screen in both console modes, the last row of 9 centred (`engine::swap::roster_grid`).
    Roster(RosterUse),
}

/// Which roster the portrait grid edits (one approved grid, four rows of the menu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RosterUse {
    /// Player Character / CPU Character: one fighter (`player_character`, `cpu_character`).
    PlayerPick,
    CpuPick,
    /// Character Cycles: the ordered rosters (`player_roster`, `cpu_roster`; ZR switches).
    Cycles,
    /// Kirby Hats: the ordered hat lists (`player_kirby_hats`, `cpu_kirby_hats`; ZR switches).
    Hats,
    /// Mash out's fighter and move (`mashout_state`, `mashout_attacker`, `mashout_grab`): A opens the chip's popup.
    Mashout,
    /// A practice opponent and its CPU, Perfect or fighter-specific mode.
    PracticeCpu(crate::model::edge_juggle::Drill),
    /// Buffs: A opens the fighter's pop-up of buff cells for the role ZR chose (`player_buffs`, `cpu_buffs`).
    Buffs,
}

/// The give-item grid's tiles (`ITEM_NAMES`: 39 items, turnip faces included).
pub const ITEM_TILES: usize = 39;
/// The stage grid's tiles: the All tile and every stage of the catalog (never a hard-coded count: lead ruling
/// 2026-11-02; the carried catalog has 115 stages, package 6 supplies the authoritative list).
pub const STAGE_TILES: usize = 118;
/// The roster grid's cells: six rows of 13 and a centred last row of 9 (`engine::swap::roster_grid::CELLS`, checked in lib.rs).
pub const ROSTER_TILES: usize = 87;
/// The roster grid's columns and rows.
pub const ROSTER_COLS: u8 = 13;
pub const ROSTER_ROWS: u8 = 7;

/// A direction of cursor movement in a grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
}

/// The geometry of one grid, fixed at open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridLayout {
    pub kind: GridKind,
    pub mode: ConsoleMode,
    pub cols: u8,
    pub rows: u8,
    /// Docked grids use the short names (SPEC-core-03 §2.5).
    pub short_names: bool,
    /// rc.14: the save's custom stages, extra tiles after the catalog on the two stage grids (counted when the grid opens).
    pub extra: u16,
}

impl GridLayout {
    pub const fn new(kind: GridKind, mode: ConsoleMode) -> GridLayout {
        if let GridKind::Roster(_) = kind {
            return GridLayout { kind, mode, cols: ROSTER_COLS, rows: ROSTER_ROWS, short_names: true, extra: 0 };
        }
        match mode {
            ConsoleMode::Docked => GridLayout { kind, mode, cols: 5, rows: 8, short_names: true, extra: 0 },
            ConsoleMode::Handheld => GridLayout { kind, mode, cols: 4, rows: 4, short_names: false, extra: 0 },
        }
    }

    /// Tiles in the whole grid.
    pub const fn tiles(&self) -> usize {
        match self.kind {
            GridKind::Items => ITEM_TILES,
            GridKind::Stages => STAGE_TILES + self.extra as usize,
            GridKind::StageChange => STAGE_TILES - 1 + self.extra as usize,
            GridKind::Roster(_) => ROSTER_TILES,
        }
    }

    /// The same grid with `n` custom stages after the catalog (stage grids only; the other grids keep their tiles).
    pub const fn with_custom_stages(mut self, n: u16) -> GridLayout {
        if matches!(self.kind, GridKind::Stages | GridKind::StageChange) {
            self.extra = n;
        }
        self
    }

    /// The tile number of the grid's first cell (1 for Change Stage, whose first tile is the first stage).
    pub const fn first(&self) -> usize {
        matches!(self.kind, GridKind::StageChange) as usize
    }

    /// Cells on a full page.
    pub const fn per_page(&self) -> usize {
        self.cols as usize * self.rows as usize
    }

    pub const fn pages(&self) -> usize {
        self.tiles().div_ceil(self.per_page())
    }

    /// Tiles on `page` (`0` past the last page).
    pub const fn page_len(&self, page: usize) -> usize {
        let start = page * self.per_page();
        if start >= self.tiles() {
            0
        } else if self.tiles() - start < self.per_page() {
            self.tiles() - start
        } else {
            self.per_page()
        }
    }

    /// The tile number (in the grid's own order) at `cell` (row-major) of `page`.
    pub const fn tile(&self, page: usize, cell: usize) -> Option<usize> {
        if cell < self.page_len(page) {
            Some(page * self.per_page() + cell + self.first())
        } else {
            None
        }
    }

    /// Where the cursor goes from `cell` on `page`: rows and columns wrap, and empty cells of the last
    /// page are skipped in the direction of the move.
    pub fn step(&self, page: usize, cell: usize, direction: Move) -> usize {
        let len = self.page_len(page);
        if len == 0 {
            return 0;
        }
        let (cols, rows) = (usize::from(self.cols), usize::from(self.rows));
        if matches!(self.kind, GridKind::Roster(_)) {
            // The renderer and carried roster center the short final row.
            // Keep the physical column when crossing rows, clamping at an edge.
            let row_len = |row: usize| len.saturating_sub(row * cols).min(cols);
            let row_start = |row: usize| (cols - row_len(row)) / 2;
            let row = cell / cols;
            let column = cell % cols + row_start(row);
            return match direction {
                Move::Left => row * cols + (cell % cols + row_len(row) - 1) % row_len(row),
                Move::Right => row * cols + (cell % cols + 1) % row_len(row),
                Move::Up | Move::Down => {
                    let next = if matches!(direction, Move::Down) { (row + 1) % rows } else { (row + rows - 1) % rows };
                    let first = row_start(next);
                    next * cols + column.clamp(first, first + row_len(next) - 1) - first
                }
            };
        }
        let (mut col, mut row) = (cell % cols, cell / cols);
        for _ in 0..cols.max(rows) {
            match direction {
                Move::Left => col = (col + cols - 1) % cols,
                Move::Right => col = (col + 1) % cols,
                Move::Up => row = (row + rows - 1) % rows,
                Move::Down => row = (row + 1) % rows,
            }
            let next = row * cols + col;
            if next < len {
                return next;
            }
        }
        cell
    }
}
