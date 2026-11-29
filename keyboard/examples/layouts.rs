//! Lists the enabled keyboard layouts and which one a language would select, without
//! switching: `cargo run -p keyboard --example layouts -- [language...]`

fn main() {
    let current = keyboard::current_layout();
    let layouts = keyboard::enabled_layouts();
    println!("current: {:?}", current.as_ref().map(|layout| &layout.id));
    for layout in &layouts {
        println!("  {} {:?}", layout.id, layout.languages);
    }
    for language in std::env::args().skip(1) {
        let choice = match logic::choose_layout(&language, current.as_ref(), &layouts) {
            logic::LayoutChoice::KeepCurrent => "keep current".to_owned(),
            logic::LayoutChoice::Switch(index) => format!("switch to {}", layouts[index].id),
            logic::LayoutChoice::NoMatch => "no match, leave as is".to_owned(),
        };
        println!("{language}: {choice}");
    }
}
