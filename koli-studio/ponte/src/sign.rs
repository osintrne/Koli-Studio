//! Le cornici e i blocchi dei programmi da terminale. Un font li disegna carattere per
//! carattere e si vedono le giunte; qui ogni pezzo arriva giusto al bordo della sua casella.

use crate::paint::Area;

/// Un pezzo da disegnare.
#[derive(Debug, PartialEq)]
pub enum Piece {
    Fill(Area),
    /// Un pieno trasparente, in ottavi.
    Shade(Area, u32),
    /// Un angolo arrotondato: il bordo di un rettangolo di cui si vede solo la casella.
    Bend(Area),
}

/// Le linee da U+2500: in su, a destra, in giù, a sinistra. 1 sottile, 2 spessa, 3 doppia;
/// `0000` le lascia al font.
const ARMS: [&[u8; 4]; 128] = [
    b"0101", b"0202", b"1010", b"2020", b"0000", b"0000", b"0000", b"0000", b"0000", b"0000",
    b"0000", b"0000", b"0110", b"0210", b"0120", b"0220", b"0011", b"0012", b"0021", b"0022",
    b"1100", b"1200", b"2100", b"2200", b"1001", b"1002", b"2001", b"2002", b"1110", b"1210",
    b"2110", b"1120", b"2120", b"2210", b"1220", b"2220", b"1011", b"1012", b"2011", b"1021",
    b"2021", b"2012", b"1022", b"2022", b"0111", b"0112", b"0211", b"0212", b"0121", b"0122",
    b"0221", b"0222", b"1101", b"1102", b"1201", b"1202", b"2101", b"2102", b"2201", b"2202",
    b"1111", b"1112", b"1211", b"1212", b"2111", b"1121", b"2121", b"2112", b"2211", b"1122",
    b"1221", b"2212", b"1222", b"2122", b"2221", b"2222", b"0000", b"0000", b"0000", b"0000",
    b"0303", b"3030", b"0310", b"0130", b"0330", b"0013", b"0031", b"0033", b"1300", b"3100",
    b"3300", b"1003", b"3001", b"3003", b"1310", b"3130", b"3330", b"1013", b"3031", b"3033",
    b"0313", b"0131", b"0333", b"1303", b"3101", b"3303", b"1313", b"3131", b"3333", b"0110",
    b"0011", b"1001", b"1100", b"0000", b"0000", b"0000", b"0001", b"1000", b"0100", b"0010",
    b"0002", b"2000", b"0200", b"0020", b"0201", b"1020", b"0102", b"2010",
];

/// Il numero di un carattere che qui si sa disegnare.
pub fn code(c: char) -> Option<i64> {
    let k = (c as u32).checked_sub(0x2500)?;
    match k {
        0..128 if ARMS[k as usize] != b"0000" => Some(i64::from(k)),
        128..160 => Some(i64::from(k)),
        _ => None,
    }
}

/// I pezzi di un carattere nella casella `a`, con le linee sottili di `t` pixel.
pub fn pieces(code: i64, a: Area, t: i32) -> Vec<Piece> {
    match code {
        109..=112 => vec![bend(code, a, t)],
        0..128 => lines(ARMS[code as usize].map(|b| b - b'0'), a, t),
        128..160 => blocks(code - 128, a),
        _ => Vec::new(),
    }
}

fn bend(code: i64, a: Area, t: i32) -> Piece {
    let (x, y) = (a.x0 + (a.x1 - a.x0 - t) / 2, a.y0 + (a.y1 - a.y0 - t) / 2);
    // Abbastanza grande perché gli altri tre angoli cadano fuori.
    let far = 2 * (a.x1 - a.x0 + a.y1 - a.y0);
    let (right, down) = (code == 109 || code == 112, code == 109 || code == 110);
    let (x0, x1) = if right { (x, x + far) } else { (x + t - far, x + t) };
    let (y0, y1) = if down { (y, y + far) } else { (y + t - far, y + t) };
    Piece::Bend(Area { x0, y0, x1, y1 })
}

fn lines(arms: [u8; 4], a: Area, t: i32) -> Vec<Piece> {
    let mut out = Vec::new();
    let (cx, cy) = (a.x0 + (a.x1 - a.x0 - t) / 2, a.y0 + (a.y1 - a.y0 - t) / 2);
    // Una linea doppia sono due sottili, una per parte del centro.
    let gap = t.max(1) + (t + 1) / 2;
    let [up, right, down, left] = arms;
    // Quanto sporge oltre il centro una linea incrociata, da una parte e dall'altra.
    let reach = |p: u8, q: u8| match p.max(q) {
        3 => gap,
        2 => t - t / 2,
        _ => 0,
    };
    for (n, &arm) in arms.iter().enumerate() {
        let lengthwise = n % 2 == 1;
        let (side_a, side_b, across) = match n {
            0 => (left, right, reach(left, right)),
            1 => (up, down, reach(up, down)),
            2 => (left, right, reach(left, right)),
            _ => (up, down, reach(up, down)),
        };
        let ahead = n == 1 || n == 2;
        // Il pezzo che parte `back` pixel prima del centro, largo `w`, spostato di `shift`.
        let mut stroke = |shift: i32, w: i32, back: i32| {
            let area = if lengthwise {
                let y0 = cy + shift;
                let (x0, x1) = if ahead { (cx - back, a.x1) } else { (a.x0, cx + t + back) };
                Area { x0, y0, x1, y1: y0 + w }
            } else {
                let x0 = cx + shift;
                let (y0, y1) = if ahead { (cy - back, a.y1) } else { (a.y0, cy + t + back) };
                Area { x0, y0, x1: x0 + w, y1 }
            };
            out.push(Piece::Fill(area));
        };
        match arm {
            1 => {
                // Si ferma sulla prima linea di una doppia che l'attraversa e non la supera.
                let crossed = side_a == 3 && side_b == 3;
                let through = arms[(n + 2) % 4] != 0;
                stroke(0, t, if crossed && !through { -gap } else { across });
            }
            2 => stroke(-(t / 2), t * 2, across),
            3 => {
                for (shift, side) in [(-gap, side_a), (gap, side_b)] {
                    let other = if shift < 0 { side_b } else { side_a };
                    let back = match (side, other) {
                        // Da questa parte c'è un'altra doppia: l'angolo resta interno.
                        (3, _) => -gap,
                        (0, 3) => gap,
                        _ => 0,
                    };
                    stroke(shift, t, back);
                }
            }
            _ => {}
        }
    }
    out
}

fn blocks(k: i64, a: Area) -> Vec<Piece> {
    let (w, h) = (a.x1 - a.x0, a.y1 - a.y0);
    let part = |n: i32, all: i32| (all * n + 4) / 8;
    let low = |n: i32| Area { y0: (a.y0 + part(8 - n, h)).min(a.y1 - 1), ..a };
    let start = |n: i32| Area { x1: a.x0 + part(n, w).max(1), ..a };
    let (mx, my) = (a.x0 + part(4, w), a.y0 + part(4, h));
    let quarter = |right: bool, down: bool| {
        Piece::Fill(Area {
            x0: if right { mx } else { a.x0 },
            x1: if right { a.x1 } else { mx },
            y0: if down { my } else { a.y0 },
            y1: if down { a.y1 } else { my },
        })
    };
    // In alto a sinistra, in alto a destra, in basso a sinistra, in basso a destra.
    let quarters = |set: [bool; 4]| {
        let at = [(false, false), (true, false), (false, true), (true, true)];
        set.into_iter()
            .zip(at)
            .filter(|(on, _)| *on)
            .map(|(_, (right, down))| quarter(right, down))
            .collect()
    };
    let (n, y) = (false, true);
    match k {
        0 => vec![Piece::Fill(Area { y1: my, ..a })],
        1..=7 => vec![Piece::Fill(low(k as i32))],
        8 => vec![Piece::Fill(a)],
        9..=15 => vec![Piece::Fill(start(16 - k as i32))],
        16 => vec![Piece::Fill(Area { x0: mx, ..a })],
        17..=19 => vec![Piece::Shade(a, 2 * (k as u32 - 16))],
        20 => vec![Piece::Fill(Area { y1: a.y0 + part(1, h).max(1), ..a })],
        21 => vec![Piece::Fill(Area { x0: a.x1 - part(1, w).max(1), ..a })],
        22 => quarters([n, n, y, n]),
        23 => quarters([n, n, n, y]),
        24 => quarters([y, n, n, n]),
        25 => quarters([y, n, y, y]),
        26 => quarters([y, n, n, y]),
        27 => quarters([y, y, y, n]),
        28 => quarters([y, y, n, y]),
        29 => quarters([n, y, n, n]),
        30 => quarters([n, y, y, n]),
        31 => quarters([n, y, y, y]),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: Area = Area { x0: 0, y0: 0, x1: 9, y1: 19 };

    fn map(c: char) -> Vec<Vec<bool>> {
        let mut m = vec![vec![false; 9]; 19];
        for p in pieces(code(c).unwrap(), CELL, 1) {
            let a = match p {
                Piece::Fill(a) | Piece::Shade(a, _) | Piece::Bend(a) => a.meet(CELL),
            };
            for y in a.y0..a.y1 {
                for x in a.x0..a.x1 {
                    m[y as usize][x as usize] = true;
                }
            }
        }
        m
    }

    #[test]
    fn edges_meet() {
        // Una linea che arriva a un bordo ci arriva per ogni carattere, alla stessa altezza.
        let row = map('─').iter().position(|r| r[0]).unwrap();
        for c in "├┼┤┬┴┌└".chars() {
            assert_eq!(map(c)[row][8], c != '┤', "{c}");
        }
        for c in "│├┤┬┼┌┐╷".chars() {
            assert!(map(c)[18][4], "{c}");
        }
        for c in "═╔╚╠╦╩╬╒╘╞".chars() {
            let on: Vec<_> = (0..19).filter(|&y| map(c)[y][8]).collect();
            let all: Vec<_> = (0..19).filter(|&y| map('═')[y][8]).collect();
            assert_eq!(on, all, "{c}");
        }
        for c in "║╔╗╠╣╦╬╓╖╥".chars() {
            let on: Vec<_> = (0..9).filter(|&x| map(c)[18][x]).collect();
            let all: Vec<_> = (0..9).filter(|&x| map('║')[18][x]).collect();
            assert_eq!(on, all, "{c}");
        }
    }

    #[test]
    fn blocks_cover() {
        let count = |c| map(c).iter().flatten().filter(|&&b| b).count();
        assert_eq!(count('█'), 9 * 19);
        assert_eq!(count('▀') + count('▄'), 9 * 19);
        assert_eq!(count('▌') + count('▐'), 9 * 19);
        assert_eq!(count('▚') + count('▞'), 9 * 19);
        assert_eq!(count('▙') + count('▝'), 9 * 19);
    }

    #[test]
    fn table_is_whole() {
        for k in 0..160u32 {
            let c = char::from_u32(0x2500 + k).unwrap();
            if let Some(n) = code(c) {
                assert!(!pieces(n, CELL, 1).is_empty(), "{c}");
            }
        }
        assert_eq!(code('A'), None);
        assert_eq!(code('╱'), None);
    }

    #[test]
    #[ignore]
    fn picture() {
        for line in ["┌┬┐╔╦╗╒╤╕╓╥╖┏┳┓", "├┼┤╠╬╣╞╪╡╟╫╢┣╋┫", "└┴┘╚╩╝╘╧╛╙╨╜┗┻┛"] {
            let maps: Vec<_> = line.chars().map(map).collect();
            for y in 0..19 {
                let row: String = maps
                    .iter()
                    .flat_map(|m| m[y].iter().map(|&b| if b { '#' } else { '.' }))
                    .collect();
                println!("{row}");
            }
        }
    }
}
