use earnest::model::{Domain, Model, model};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Line {
    L0,
    L1,
    L2,
    L3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Row {
    c0: bool,
    c1: bool,
    c2: bool,
    c3: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct GameOfLife {
    r0: Row,
    r1: Row,
    r2: Row,
    r3: Row,
}

fn before(line: Line) -> Option<Line> {
    match line {
        Line::L0 => None,
        Line::L1 => Some(Line::L0),
        Line::L2 => Some(Line::L1),
        Line::L3 => Some(Line::L2),
    }
}

fn after(line: Line) -> Option<Line> {
    match line {
        Line::L0 => Some(Line::L1),
        Line::L1 => Some(Line::L2),
        Line::L2 => Some(Line::L3),
        Line::L3 => None,
    }
}

fn pick(row: Row, column: Line) -> bool {
    match column {
        Line::L0 => row.c0,
        Line::L1 => row.c1,
        Line::L2 => row.c2,
        Line::L3 => row.c3,
    }
}

#[model]
impl GameOfLife {
    fn row(&self, line: Line) -> Row {
        match line {
            Line::L0 => self.r0,
            Line::L1 => self.r1,
            Line::L2 => self.r2,
            Line::L3 => self.r3,
        }
    }

    fn alive(&self, line: Option<Line>, column: Option<Line>) -> bool {
        if let Some(l) = line {
            if let Some(c) = column { pick(self.row(l), c) } else { false }
        } else {
            false
        }
    }

    fn score(&self, line: Line, column: Line) -> u8 {
        u8::from(self.alive(before(line), before(column)))
            + u8::from(self.alive(before(line), Some(column)))
            + u8::from(self.alive(before(line), after(column)))
            + u8::from(self.alive(Some(line), before(column)))
            + u8::from(self.alive(Some(line), after(column)))
            + u8::from(self.alive(after(line), before(column)))
            + u8::from(self.alive(after(line), Some(column)))
            + u8::from(self.alive(after(line), after(column)))
    }

    fn lives(&self, line: Line, column: Line) -> bool {
        let score = self.score(line, column);
        if pick(self.row(line), column) { score == 2 || score == 3 } else { score == 3 }
    }

    fn next_row(&self, line: Line) -> Row {
        Row {
            c0: self.lives(line, Line::L0),
            c1: self.lives(line, Line::L1),
            c2: self.lives(line, Line::L2),
            c3: self.lives(line, Line::L3),
        }
    }

    #[action("every cell updates at once")]
    fn generation(&self) -> Self {
        Self {
            r0: self.next_row(Line::L0),
            r1: self.next_row(Line::L1),
            r2: self.next_row(Line::L2),
            r3: self.next_row(Line::L3),
        }
    }

    #[rule("Every cell is alive or dead")]
    fn type_ok(&self) -> bool {
        true
    }
}
