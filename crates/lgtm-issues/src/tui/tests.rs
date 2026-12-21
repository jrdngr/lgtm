use lgtm_tui_kit::flow;
use lgtm_tui_kit::paint::Canvas;

use super::keys::alt_digit;
use super::*;

fn rows_of(issues: &Issues, width: u16) -> (u16, Vec<String>) {
    let area = Rect::new(0, 0, width, 6);
    let mut buf = ratatui::buffer::Buffer::empty(area);
    let (left, right) = issues.title();
    let n = flow::draw(
        &mut Canvas::new(&mut buf, area),
        (0, 0),
        width - 1,
        &left,
        &right,
    );
    let rows = (0..area.height)
        .map(|y| {
            let row: String = (0..width).map(|x| buf[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect();
    (n, rows)
}

#[test]
fn the_title_wraps_its_counts_onto_more_rows_instead_of_overlapping() {
    let dir = tempfile::tempdir().unwrap();
    let issues = Issues::new(Folder::init(dir.path()).unwrap(), "jordan".into());
    let (n, rows) = rows_of(&issues, 200);
    assert_eq!(n, 1);
    assert!(rows[0].starts_with("issues  "));
    assert!(rows[0].ends_with("✓ 0"));
    let (n, rows) = rows_of(&issues, 14);
    assert!(n > 3);
    assert_eq!(rows[0], "issues");
    let counts: Vec<&str> = rows[2..n as usize]
        .iter()
        .flat_map(|r| r.split("  "))
        .collect();
    assert_eq!(counts.first(), Some(&"● 0"));
    assert_eq!(counts.last(), Some(&"✓ 0"));
    assert!(counts.iter().all(|c| c.chars().count() == 3));
}

#[test]
fn space_m_switches_only_to_the_modes_the_host_offers() {
    let dir = tempfile::tempdir().unwrap();
    let mut issues = Issues::new(Folder::init(dir.path()).unwrap(), "jordan".into());
    issues.set_modes(vec![Mode::Editor]);
    let press = |i: &mut Issues, c| i.key(KeyEvent::from(KeyCode::Char(c)));
    press(&mut issues, ' ');
    press(&mut issues, 'm');
    assert_eq!(
        issues.space_menu(),
        [("e".to_string(), "editor".to_string())]
    );
    assert_eq!(press(&mut issues, 'r'), Outcome::None);
    press(&mut issues, ' ');
    press(&mut issues, 'm');
    assert_eq!(press(&mut issues, 'e'), Outcome::Mode(Mode::Editor));
}

#[test]
fn option_digits_come_as_alt_or_as_mac_option_characters() {
    let key = |c, m| KeyEvent::new(KeyCode::Char(c), m);
    assert_eq!(alt_digit(&key('3', KeyModifiers::ALT)), Some(3));
    assert_eq!(alt_digit(&key('£', KeyModifiers::NONE)), Some(3));
    assert_eq!(alt_digit(&key('ª', KeyModifiers::NONE)), Some(9));
    assert_eq!(alt_digit(&key('3', KeyModifiers::NONE)), None);
    assert_eq!(alt_digit(&key('0', KeyModifiers::ALT)), None);
}
