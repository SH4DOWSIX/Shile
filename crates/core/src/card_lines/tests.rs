//! Tests for laying out the icons view in lines of cards, with group headings between them.

use super::*;

/// 100 × 80 cards, 10 px gaps, 16 px in from the left and 12 px from each line's top; 4 to a
/// line, 10 cards: lines of 4, 4 and 2.
const GRID: CardGrid = CardGrid {
    card_w: 100.0,
    card_h: 80.0,
    pitch_x: 110.0,
    pitch_y: 92.0,
    inset_x: 16.0,
    inset_y: 12.0,
    per_line: 4,
    count: 10,
};

/// Headings 30 px high.
const HEADING: f32 = 30.0;

fn plain() -> CardLines {
    CardLines::new(GRID, HEADING, &[])
}

fn group(first_row: usize, total: usize, collapsed: bool) -> Group {
    Group {
        label: format!("from {first_row}"),
        total,
        collapsed,
        heading_line: 0,
        first_row,
        shown: if collapsed { 0 } else { total },
    }
}

/// Three groups over 9 cards: 6 cards (lines of 4 and 2), one folded away (2 items), then 3.
/// Lines: heading 0, cards 0–3, cards 4–5, heading 1, heading 2, cards 6–8.
fn grouped() -> CardLines {
    let groups = [group(0, 6, false), group(6, 2, true), group(6, 3, false)];
    CardLines::new(CardGrid { count: 9, ..GRID }, HEADING, &groups)
}

#[test]
fn ungrouped_cards_fill_lines() {
    let lines = plain();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines.line(2), Some(GridLine::Cards { first: 8, len: 2 }));
    assert_eq!(lines.line(3), None);
    assert_eq!(lines.tops(), &[0.0, 92.0, 184.0, 276.0]);
    assert_eq!(lines.line_of(5), 1);
    assert_eq!(lines.line_of(9), 2);
    // No cards: no lines.
    let empty = CardLines::new(CardGrid { count: 0, ..GRID }, HEADING, &[]);
    assert!(empty.is_empty());
    assert_eq!(empty.line_of(0), 0);
}

#[test]
fn each_group_starts_on_a_fresh_line_under_its_heading() {
    let lines = grouped();
    assert_eq!(
        (0..lines.len())
            .filter_map(|i| lines.line(i))
            .collect::<Vec<_>>(),
        vec![
            GridLine::Heading(0),
            GridLine::Cards { first: 0, len: 4 },
            GridLine::Cards { first: 4, len: 2 },
            // The folded group: its heading only.
            GridLine::Heading(1),
            GridLine::Heading(2),
            GridLine::Cards { first: 6, len: 3 },
        ]
    );
    assert_eq!(
        lines.tops(),
        &[0.0, 30.0, 122.0, 214.0, 244.0, 274.0, 366.0]
    );
    assert_eq!(lines.line_of(5), 2);
    assert_eq!(lines.line_of(6), 5);
}

#[test]
fn left_and_right_run_on_across_lines() {
    let lines = plain();
    assert_eq!(lines.target(Some(3), Step::Right), Some(4));
    assert_eq!(lines.target(Some(4), Step::Left), Some(3));
    assert_eq!(lines.target(Some(0), Step::Left), Some(0));
    assert_eq!(lines.target(Some(9), Step::Right), Some(9));
    // No cursor yet: the first card.
    assert_eq!(lines.target(None, Step::Down), Some(0));
    // Nothing to move to.
    let empty = CardLines::new(CardGrid { count: 0, ..GRID }, HEADING, &[]);
    assert_eq!(empty.target(Some(0), Step::Right), None);
    // Across groups too.
    assert_eq!(grouped().target(Some(5), Step::Right), Some(6));
    assert_eq!(grouped().target(Some(6), Step::Left), Some(5));
}

#[test]
fn up_and_down_keep_the_column() {
    let lines = plain();
    assert_eq!(lines.target(Some(1), Step::Down), Some(5));
    assert_eq!(lines.target(Some(5), Step::Up), Some(1));
    // The top line stays put going up.
    assert_eq!(lines.target(Some(2), Step::Up), Some(2));
    // Down from column 3 of the middle line: the last line is shorter, so the last card.
    assert_eq!(lines.target(Some(7), Step::Down), Some(9));
    assert_eq!(lines.target(Some(5), Step::Down), Some(9));
    assert_eq!(lines.target(Some(4), Step::Down), Some(8));
    // On the last line, down stays put.
    assert_eq!(lines.target(Some(8), Step::Down), Some(8));
}

#[test]
fn up_and_down_cross_into_the_next_group() {
    let lines = grouped();
    // From the group's short last line into the next shown group (the folded one skipped).
    assert_eq!(lines.target(Some(4), Step::Down), Some(6));
    assert_eq!(lines.target(Some(5), Step::Down), Some(7));
    // Column 3 above a line of 2: its last card.
    assert_eq!(lines.target(Some(3), Step::Down), Some(5));
    // And back up: column 2 over a line of 2 lands on its last card.
    assert_eq!(lines.target(Some(8), Step::Up), Some(5));
    assert_eq!(lines.target(Some(6), Step::Up), Some(4));
    // The last line stays put going down.
    assert_eq!(lines.target(Some(8), Step::Down), Some(8));
}

#[test]
fn pages_move_whole_lines_and_stop_at_the_ends() {
    let lines = plain();
    assert_eq!(lines.target(Some(1), Step::LinesDown(2)), Some(9));
    assert_eq!(lines.target(Some(0), Step::LinesDown(2)), Some(8));
    assert_eq!(lines.target(Some(0), Step::LinesDown(9)), Some(8));
    assert_eq!(lines.target(Some(9), Step::LinesUp(9)), Some(1));
    assert_eq!(lines.target(Some(6), Step::LinesUp(1)), Some(2));
    // Grouped: lines of cards are counted, headings aren't.
    let lines = grouped();
    assert_eq!(lines.target(Some(0), Step::LinesDown(9)), Some(6));
    assert_eq!(lines.target(Some(8), Step::LinesUp(9)), Some(2));
    assert_eq!(lines.target(Some(1), Step::LinesDown(2)), Some(7));
}

#[test]
fn a_box_touches_the_cards_it_overlaps() {
    let lines = plain();
    // Inside card 0 alone.
    let hit = lines.hit((20.0, 20.0), (30.0, 30.0)).unwrap();
    assert_eq!(hit.items, vec![0]);
    // From inside card 1 to inside card 6: columns 1–2, lines 0–1.
    let hit = lines.hit((140.0, 20.0), (250.0, 110.0)).unwrap();
    assert_eq!(hit.items, vec![1, 2, 5, 6]);
    assert_eq!((hit.anchor, hit.cursor), (1, 6));
    // Dragged the other way: the same cards, anchor and cursor swapped.
    let back = lines.hit((250.0, 110.0), (140.0, 20.0)).unwrap();
    assert_eq!(back.items, vec![1, 2, 5, 6]);
    assert_eq!((back.anchor, back.cursor), (6, 1));
}

#[test]
fn a_box_in_the_gaps_or_empty_space_touches_nothing() {
    let lines = plain();
    // In the gap between cards 0 and 1 (x 116–126).
    assert_eq!(lines.hit((118.0, 20.0), (124.0, 60.0)), None);
    // Above the first line's cards.
    assert_eq!(lines.hit((20.0, 1.0), (60.0, 10.0)), None);
    // Left of the first card.
    assert_eq!(lines.hit((2.0, 20.0), (10.0, 60.0)), None);
    // Right of the last column.
    assert_eq!(lines.hit((470.0, 20.0), (500.0, 60.0)), None);
    // Under the short last line's cards: only cards that exist count.
    assert_eq!(lines.hit((350.0, 200.0), (440.0, 260.0)), None);
    // An empty grid.
    let empty = CardLines::new(CardGrid { count: 0, ..GRID }, HEADING, &[]);
    assert_eq!(empty.hit((0.0, 0.0), (500.0, 500.0)), None);
}

#[test]
fn a_box_reaching_past_the_edges_takes_the_cards_it_crosses() {
    let lines = plain();
    // From the empty space left of everything to the middle of card 5.
    let hit = lines.hit((0.0, 0.0), (180.0, 130.0)).unwrap();
    assert_eq!(hit.items, vec![0, 1, 4, 5]);
    // Far past the right and bottom: every card.
    let all = lines.hit((0.0, 0.0), (5000.0, 5000.0)).unwrap();
    assert_eq!(all.items, (0..10).collect::<Vec<_>>());
}

#[test]
fn a_box_over_headings_takes_the_cards_on_either_side() {
    let lines = grouped();
    // Only on the last heading (its line runs 244–274; the cards below start at 286).
    assert_eq!(lines.hit((20.0, 245.0), (60.0, 270.0)), None);
    // From the second line of cards, across both headings, into the last group.
    let hit = lines.hit((20.0, 140.0), (250.0, 300.0)).unwrap();
    assert_eq!(hit.items, vec![4, 5, 6, 7, 8]);
    assert_eq!((hit.anchor, hit.cursor), (4, 8));
    // Everything.
    let all = lines.hit((0.0, 0.0), (5000.0, 5000.0)).unwrap();
    assert_eq!(all.items, (0..9).collect::<Vec<_>>());
}
