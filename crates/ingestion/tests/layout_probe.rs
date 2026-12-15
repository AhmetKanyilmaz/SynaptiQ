//! Optional local diagnostic. It never prints document text or coordinates.
use pdf_extract::{MediaBox, OutputDev, OutputError, Transform};
use std::collections::BTreeMap;

#[derive(Default)]
struct Positions(Vec<(i64, i64, String)>);

impl OutputDev for Positions {
    fn begin_page(
        &mut self,
        _: u32,
        _: &MediaBox,
        _: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn output_character(
        &mut self,
        trm: &Transform,
        _: f64,
        _: f64,
        _: f64,
        character: &str,
    ) -> Result<(), OutputError> {
        self.0.push((
            (trm.m32 * 2.0).round() as i64,
            (trm.m31 * 2.0).round() as i64,
            character.to_owned(),
        ));
        Ok(())
    }
    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

#[test]
#[ignore = "requires an explicitly selected local PDF"]
fn compare_pdf_positions_without_printing_content() {
    let file = std::env::var_os("RUST_RAG_TEST_TRANSCRIPT").unwrap();
    let bytes = std::fs::read(file).unwrap();
    let pdf = pdf_extract::Document::load_mem(&bytes).unwrap();
    let plain =
        rust_rag_ingestion::ingest_bytes("document.pdf", &bytes, &Default::default()).unwrap();
    for page in pdf.get_pages().keys().copied() {
        let mut positional = Positions::default();
        pdf_extract::output_doc_page(&pdf, &mut positional, page).unwrap();
        let mut rows: BTreeMap<i64, Vec<(i64, String)>> = BTreeMap::new();
        for (y, x, c) in positional.0 {
            rows.entry(y).or_default().push((x, c));
        }
        let mut chars = BTreeMap::<char, usize>::new();
        for c in rows
            .values()
            .flatten()
            .flat_map(|(_, s)| s.chars())
            .filter(|c| !c.is_whitespace())
        {
            *chars.entry(c).or_default() += 1;
        }
        let mut existing = BTreeMap::<char, usize>::new();
        for c in plain
            .chunks
            .iter()
            .filter(|chunk| chunk.source.page_number == Some(page))
            .flat_map(|chunk| chunk.text.chars())
            .filter(|c| !c.is_whitespace())
        {
            *existing.entry(c).or_default() += 1;
        }
        let missing: usize = chars
            .iter()
            .map(|(c, n)| n.saturating_sub(*existing.get(c).unwrap_or(&0)))
            .sum();
        eprintln!(
            "page={page} positional_rows={} positioned_characters={} missing_characters={missing}",
            rows.len(),
            chars.values().sum::<usize>()
        );
    }
}

#[test]
#[ignore = "requires generated fictional invoice PDFs"]
fn synthetic_barcode_position_diagnostic() {
    let root = std::path::PathBuf::from(std::env::var_os("RUST_RAG_INVOICE_FIXTURES").unwrap());
    let data = std::fs::read(root.join("single.pdf")).unwrap();
    let pdf = pdf_extract::Document::load_mem(&data).unwrap();
    let mut positions = Positions::default();
    pdf_extract::output_doc_page(&pdf, &mut positions, 1).unwrap();
    let mut rows: BTreeMap<i64, Vec<(i64, String)>> = BTreeMap::new();
    for (y, x, c) in positions.0 {
        rows.entry(y).or_default().push((x, c));
    }
    let mut found = false;
    for mut row in rows.into_values() {
        row.sort_by_key(|(x, _)| *x);
        let text: String = row.iter().map(|(_, c)| c.as_str()).collect();
        if text.contains("PRD011") {
            let start = text.find("8690000000011").unwrap();
            let positions: Vec<_> = row
                .iter()
                .flat_map(|(x, s)| s.chars().map(move |_| *x))
                .collect();
            let gaps: Vec<_> = positions[start..start + 13]
                .windows(2)
                .map(|x| x[1] - x[0])
                .collect();
            eprintln!("synthetic_barcode_character_gaps_half_points={gaps:?}");
            found = true;
        }
    }
    assert!(found);
}

#[test]
#[ignore = "requires generated fictional invoice PDFs"]
fn synthetic_position_rows_keep_product_and_barcode_together() {
    let root = std::path::PathBuf::from(std::env::var_os("RUST_RAG_INVOICE_FIXTURES").unwrap());
    for (name, pages) in [("single.pdf", 1), ("multi.pdf", 2)] {
        let data = std::fs::read(root.join(name)).unwrap();
        let pdf = pdf_extract::Document::load_mem(&data).unwrap();
        let mut matched = 0;
        let mut wrong_page = 0;
        for page in pdf.get_pages().keys().copied() {
            let mut positions = Positions::default();
            pdf_extract::output_doc_page(&pdf, &mut positions, page).unwrap();
            let mut rows: BTreeMap<i64, Vec<(i64, String)>> = BTreeMap::new();
            for (y, x, c) in positions.0 {
                rows.entry(y).or_default().push((x, c));
            }
            let mut output = String::new();
            for mut row in rows.into_values().rev() {
                row.sort_by_key(|(x, _)| *x);
                let text: String = row.iter().map(|(_, c)| c.as_str()).collect();
                let mut previous = None;
                for (x, c) in &row {
                    if previous.is_some_and(|last| *x - last > 18) {
                        output.push(' ');
                    }
                    output.push_str(c);
                    previous = Some(*x);
                }
                output.push('\n');
                for i in 1..=30 {
                    if text.contains(&format!("PRD{i:03}"))
                        && text.contains(&format!("869000000{i:04}"))
                    {
                        matched += 1;
                        let expected = if pages == 1 || i <= 15 { 1 } else { 2 };
                        wrong_page += usize::from(page != expected);
                    }
                }
            }
            std::fs::write(root.join(format!("{name}-page{page}.txt")), output).unwrap();
        }
        eprintln!("{name} matched_rows={matched}/30 wrong_page={wrong_page}");
        assert_eq!(matched, 30);
        assert_eq!(wrong_page, 0);
    }
}
