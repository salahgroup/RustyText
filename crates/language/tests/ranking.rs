use rt_core::Language;
use rt_language::Dictionaries;

#[test]
fn common_misspellings() -> Result<(), &'static str> {
    let dict = Dictionaries::bundled();
    for (tag, corpus, min) in
        [("fr", include_str!("fr.txt"), 80), ("en-US", include_str!("en.txt"), 60), ("en-GB", include_str!("en.txt"), 60)]
    {
        let lang = Language(tag.into());
        let (mut first, mut three, mut flagged) = (0, 0, 0);
        let total = corpus.lines().count();
        assert!(total >= min);
        for line in corpus.lines() {
            let (typo, expected) = line.split_once(' ').ok_or("missing correction")?;
            let options = dict.suggest(typo, &lang);
            let found = !dict.check(typo, &lang).is_empty();
            flagged += usize::from(found);
            let rank = options.iter().position(|s| s.replace('’', "'") == expected);
            first += usize::from(rank == Some(0));
            three += usize::from(rank.is_some_and(|r| r < 3));
            if rank != Some(0) {
                println!("{tag} {line} {found} {:?}", options.iter().take(3).collect::<Vec<_>>())
            }
        }
        assert!(first * 100 >= 80 * total);
        println!("{tag} total {total} flagged {flagged} first {first} top3 {three}");
    }
    Ok(())
}

#[test]
fn priority_and_spacing() {
    let dict = Dictionaries::bundled();
    for (word, target) in [
        ("connection", "connexion"),
        ("biensûr", "bien sûr"),
        ("parmis", "parmi"),
        ("dévelopement", "développement"),
        ("trèsbien", "très bien"),
    ] {
        let options = dict.suggest(word, &Language::default());
        assert_eq!(options.first().map(String::as_str), Some(target), "{word} {options:?}");
    }
}
