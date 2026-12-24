use super::read::any;
use super::style::{Citer, Piece, Style, entry, pieces};
use super::*;
use crate::markup::{ITALIC, SUP, plain};

const RIS: &str = "TY  - JOUR\r\nAU  - Yam, Sarath\r\nAU  - Lee, Jin-Ho\r\nAU  - World Food Programme,\r\nTI  - Mapping rice with Sentinel-1\r\nT2  - Remote Sensing of Environment\r\nJ2  - Remote Sens. Environ.\r\nPY  - 2024/03/01\r\nVL  - 301\r\nIS  - 2\r\nSP  - 113\r\nEP  - 127\r\nDO  - https://doi.org/10.1016/j.rse.2024.0001\r\nER  - \r\n\r\nTY  - BOOK\r\nAU  - Jensen, John R.\r\nTI  - Introductory digital image processing\r\nPY  - 2015\r\nET  - 4\r\nPB  - Pearson\r\nER  - \r\n";

#[test]
fn every_kind_of_file_reads_alike() {
    let ris = any(RIS).unwrap();
    assert_eq!(ris.len(), 2);
    let a = &ris[0];
    assert_eq!((a.year.as_str(), a.pages.as_str(), a.doi.as_str()), ("2024", "113-127", "10.1016/j.rse.2024.0001"));
    assert_eq!((a.container.as_str(), a.short.as_str()), ("Remote Sensing of Environment", "Remote Sens. Environ."));
    assert!(a.authors[2].given.is_empty() && a.authors[2].family == "World Food Programme");
    let xml = r#"<?xml version="1.0"?><xml><records><record><rec-number>12</rec-number><ref-type name="Journal Article">17</ref-type><contributors><authors><author><style face="normal">Yam, Sarath</style></author><author><style>Lee, Jin-Ho</style></author></authors></contributors><titles><title><style>Mapping </style><style face="italic">Oryza</style><style> fields</style></title><secondary-title>Remote Sensing</secondary-title></titles><pages>1-9</pages><volume>12</volume><number>3</number><dates><year><style>2024</style></year></dates><electronic-resource-num>10.3390/rs12030001</electronic-resource-num></record></records></xml>"#;
    let x = &any(xml).unwrap()[0];
    assert_eq!((x.title.as_str(), x.record, x.issue.as_str()), ("Mapping Oryza fields", 12, "3"));
    let enw = "%0 Thesis\n%A Yam, Sarath\n%T Drought in Kampong Speu\n%D 2020\n%I Wuhan University\n%9 Master's thesis\n\n%0 Report\n%A Ministry of Agriculture,\n%T Annual report\n%D 2023\n%I MAFF\n";
    let e = any(enw).unwrap();
    assert_eq!((e[0].kind, e[0].publisher.as_str(), e[1].kind), (Kind::Thesis, "Wuhan University", Kind::Report));
    let bib = r#"@string{rs = "Remote Sensing"}
@comment{x}
@article{yam24, author = {Yam, Sarath and {Food and Agriculture Organization} and Jan van der Berg and M{\"u}ller, J{\'e}r{\^o}me}, title={{NDVI} \& rice in the {Tonle Sap}}, journal = rs, year = 2024, volume={12}, number="3", pages = {1--9}}
@inproceedings{b, author="A. B. Smith", title="Radar", booktitle={Proc. IGARSS}, year={2019}}"#;
    let b = any(bib).unwrap();
    assert_eq!(b.len(), 2);
    assert_eq!(
        (b[0].title.as_str(), b[0].container.as_str(), b[0].pages.as_str()),
        ("NDVI & rice in the Tonle Sap", "Remote Sensing", "1-9")
    );
    let names: Vec<String> = b[0].authors.iter().map(Name::list).collect();
    assert_eq!(names, ["Yam, Sarath", "Food and Agriculture Organization", "van der Berg, Jan", "Müller, Jérôme"]);
    let nbib = "PMID- 1\nTI  - A long title that\n      goes on.\nFAU - Yam, Sarath\nAU  - Yam S\nJT  - The Lancet\nDP  - 2021 Mar\nVI  - 5\nPG  - 12-20\nLID - 10.1016/S1 [doi]\n";
    let n = &any(nbib).unwrap()[0];
    assert_eq!(
        (n.title.as_str(), n.authors.len(), n.year.as_str(), n.doi.as_str()),
        ("A long title that goes on", 1, "2021", "10.1016/S1")
    );
    assert!(any("nothing here").is_err());
    assert!(any("<html>").is_err());
}

#[test]
fn written_files_read_back() {
    let mut lib = Vec::new();
    add(&mut lib, any(RIS).unwrap());
    assert_eq!(lib.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["Yam2024", "Jensen2015"]);
    for text in [write::ris(&lib), write::bibtex(&lib)] {
        let back = any(&text).unwrap();
        for (a, b) in lib.iter().zip(&back) {
            assert_eq!(
                (&a.key, &a.title, &a.authors, &a.pages, &a.doi, &a.volume),
                (&b.key, &b.title, &b.authors, &b.pages, &b.doi, &b.volume)
            );
            assert_eq!(a.kind, b.kind);
        }
    }
    // The same again isn't added; another of the same author and year has a key of its own.
    assert_eq!(add(&mut lib, any(RIS).unwrap()), (0, 2));
    let more = Reference { title: "Other".into(), authors: vec![Name::listed("Yam, Sarath")], year: "2024".into(), ..Default::default() };
    assert_eq!(add(&mut lib, vec![more]), (1, 0));
    assert_eq!(lib[2].key, "Yam2024b");
}

#[test]
fn each_style_writes_an_article_and_a_book() {
    let refs = any(RIS).unwrap();
    let said = |s: Style, i: usize| plain(&entry(s, &refs[i], &refs[i].year));
    assert_eq!(
        said(Style::Apa, 0),
        "Yam, S., Lee, J.-H., & World Food Programme. (2024). Mapping rice with Sentinel-1. Remote Sensing of Environment, 301(2), 113–127. https://doi.org/10.1016/j.rse.2024.0001"
    );
    assert_eq!(said(Style::Apa, 1), "Jensen, J. R. (2015). Introductory digital image processing (4th ed.). Pearson.");
    assert_eq!(
        said(Style::Elsevier, 0),
        "Yam, S., Lee, J.-H., World Food Programme, 2024. Mapping rice with Sentinel-1. Remote Sens. Environ. 301, 113–127. https://doi.org/10.1016/j.rse.2024.0001."
    );
    assert_eq!(
        said(Style::Ieee, 0),
        "S. Yam, J.-H. Lee, and World Food Programme, “Mapping rice with Sentinel-1,” Remote Sens. Environ., vol. 301, no. 2, pp. 113–127, 2024, doi: 10.1016/j.rse.2024.0001."
    );
    assert_eq!(
        said(Style::Mdpi, 0),
        "Yam, S.; Lee, J.-H.; World Food Programme. Mapping rice with Sentinel-1. Remote Sens. Environ. 2024, 301, 113–127. https://doi.org/10.1016/j.rse.2024.0001."
    );
    assert_eq!(
        said(Style::Vancouver, 0),
        "Yam S, Lee JH, World Food Programme. Mapping rice with Sentinel-1. Remote Sens. Environ. 2024;301(2):113–127. doi:10.1016/j.rse.2024.0001"
    );
    assert_eq!(
        said(Style::Nature, 0),
        "Yam, S., Lee, J.-H. & World Food Programme. Mapping rice with Sentinel-1. Remote Sens. Environ. 301, 113–127 (2024). https://doi.org/10.1016/j.rse.2024.0001"
    );
    assert_eq!(
        said(Style::Harvard, 0),
        "Yam, S., Lee, J.-H. and World Food Programme (2024) ‘Mapping rice with Sentinel-1’, Remote Sensing of Environment, 301(2), pp. 113–127. Available at: https://doi.org/10.1016/j.rse.2024.0001."
    );
    assert_eq!(
        said(Style::Chicago, 0),
        "Yam, Sarath, Jin-Ho Lee, and World Food Programme. 2024. “Mapping rice with Sentinel-1.” Remote Sensing of Environment 301 (2): 113–127. https://doi.org/10.1016/j.rse.2024.0001."
    );
    // Whatever is missing leaves no empty brackets or doubled signs.
    for s in Style::ALL {
        for kind in Kind::ALL {
            for full in [false, true] {
                let r = Reference { kind, ..if full { refs[0].clone() } else { Reference { title: "A?".into(), ..Default::default() } } };
                let t = plain(&entry(s, &r, &r.year));
                for bad in ["()", "[]", ",,", "..", "  ", ", .", "?."] {
                    assert!(!t.contains(bad), "{s:?} {kind:?}: {t}");
                }
            }
        }
    }
}

#[test]
fn the_text_cites_in_each_style() {
    let mut lib = Vec::new();
    add(&mut lib, any(RIS).unwrap());
    let one =
        |t: &str, y: &str, who: &str| Reference { title: t.into(), year: y.into(), authors: vec![Name::listed(who)], ..Default::default() };
    add(&mut lib, vec![one("Second", "2015", "Jensen, John R."), one("Soils", "2010", "Chan, Dara"), one("Water", "2011", "Chan, Dara")]);
    let text =
        ["First [@Jensen2015b] and [@Yam2024, p. 12; @Jensen2015].", "As @Chan2010 say [@Chan2010; @Chan2011; @Nobody1999], a@b.org."];
    let said = |s: Style| {
        let c = Citer::new(s, &lib, text.iter().copied(), false);
        assert_eq!(c.missing, ["Nobody1999"]);
        text.map(|t| plain(&c.write(t, &|_| None))).join(" ")
    };
    assert_eq!(
        said(Style::Apa),
        "First (Jensen, 2015b) and (Jensen, 2015a; Yam et al., 2024, p. 12). As Chan (2010) say (Chan, 2010, 2011; Nobody1999?), a@b.org."
    );
    assert_eq!(said(Style::Ieee), "First [1] and [2, p. 12], [3]. As Chan [4] say [4], [5], Nobody1999?, a@b.org.");
    assert_eq!(said(Style::Mdpi), "First [1] and [2, p. 12,3]. As Chan [4] say [4,5,Nobody1999?], a@b.org.");
    let c = Citer::new(Style::Nature, &lib, text.iter().copied(), false);
    assert!(c.write(text[0], &|_| None).starts_with(&format!("First{SUP}1{SUP}")));
    assert_eq!(c.list().iter().filter_map(|l| l.0.clone()).collect::<Vec<_>>(), ["1.", "2.", "3.", "4.", "5."]);
    let c = Citer::new(Style::Apa, &lib, text.iter().copied(), false);
    let list: Vec<String> = c.list().iter().map(|l| plain(&l.1).chars().take(22).collect()).collect();
    assert_eq!(
        list,
        ["Chan, D. (2010). Soils", "Chan, D. (2011). Water", "Jensen, J. R. (2015a).", "Jensen, J. R. (2015b).", "Yam, S., Lee, J.-H., &"]
    );
    assert!(c.list()[0].1.contains(ITALIC) || !c.list()[2].1.is_empty());
    // A figure of the document itself.
    let x = c.write("See [@fig:a] and [-@Yam2024].", &|k| (k == "fig:a").then(|| "Figure 1".to_string()));
    assert_eq!(plain(&x), "See Figure 1 and (2024).");
    assert_eq!(pieces("[1] and [see]"), [Piece::Text("[1] and [see]".into())]);
}

#[test]
fn crossref_answers_are_read() {
    let v = serde_json::json!({"type": "journal-article", "title": ["Rice <i>area</i>"], "author": [{"family": "Yam", "given": "Sarath"}, {"name": "WFP"}], "container-title": ["Remote Sensing"], "issued": {"date-parts": [[2022, 3]]}, "volume": "14", "page": "1-9", "DOI": "10.3390/rs14"});
    let r = Reference::from_crossref(&v).unwrap();
    assert_eq!((r.title.as_str(), r.year.as_str(), r.authors.len(), r.lacks().len()), ("Rice area", "2022", 2, 0));
    assert_eq!(doi_of("see https://doi.org/10.3390/rs14.").as_deref(), Some("10.3390/rs14"));
    assert_eq!(doi_of("version 10.5"), None);
}
