//! Fase 2 (PLANO-LACUNAS 2.1): leitura de planilhas `.xlsx` para importação.
//!
//! Este módulo é somente leitura e não toca o cofre: valida extensão,
//! conteúdo e limites (20 MiB e 50.000 linhas) e devolve as linhas como
//! texto, para a interface reaproveitar exatamente o mesmo fluxo de
//! mapeamento/prévia/deduplicação/conciliação já usado para CSV/OFX.
//! Apenas os valores armazenados nas células são lidos: fórmulas **não**
//! são recalculadas nem macros executadas (planilhas costumam guardar o
//! último valor calculado; célula sem valor calculado volta vazia e gera
//! erro por linha na prévia, nunca um número inventado). Arquivos `.xlsm`
//! (com macros), `.xls` antigos ou protegidos por senha são recusados.

use base64::{alphabet, engine::general_purpose, Engine as _};
use calamine::{open_workbook_from_rs, Data, Range, Reader, Xlsx};
use std::io::Cursor;

/// Tamanho máximo do arquivo `.xlsx` (20 MiB).
pub const MAX_XLSX_BYTES: usize = 20 * 1024 * 1024;
/// Número máximo de linhas da planilha escolhida (incluindo o cabeçalho).
pub const MAX_XLSX_ROWS: usize = 50_000;

const ERR_EXTENSION: &str =
    "Envie um arquivo .xlsx válido. Macros (.xlsm), formatos antigos (.xls) e outros formatos não são aceitos.";
const ERR_TOO_LARGE: &str = "Arquivo .xlsx excede o limite de 20 MiB.";
const ERR_CONTENT: &str =
    "O arquivo não é uma planilha .xlsx válida (conteúdo inválido).";
const ERR_UNREADABLE: &str =
    "Não foi possível ler a planilha .xlsx. O arquivo pode estar corrompido ou protegido por senha.";
const ERR_BASE64: &str = "Conteúdo do arquivo inválido para leitura.";

fn validate_file(bytes: &[u8], file_name: &str) -> Result<(), String> {
    let extension = std::path::Path::new(file_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");
    if !extension.eq_ignore_ascii_case("xlsx") {
        return Err(ERR_EXTENSION.into());
    }
    if bytes.len() > MAX_XLSX_BYTES {
        return Err(ERR_TOO_LARGE.into());
    }
    // Todo .xlsx é um pacote ZIP: assinatura "PK" nos dois primeiros bytes.
    if bytes.len() < 4 || &bytes[..2] != b"PK" {
        return Err(ERR_CONTENT.into());
    }
    Ok(())
}

fn open_workbook<'a>(
    bytes: &'a [u8],
    file_name: &str,
) -> Result<Xlsx<Cursor<&'a [u8]>>, String> {
    validate_file(bytes, file_name)?;
    open_workbook_from_rs(Cursor::new(bytes)).map_err(|_| ERR_UNREADABLE.to_string())
}

/// Nomes das planilhas de um `.xlsx`, na ordem do arquivo.
pub fn sheet_names(bytes: &[u8], file_name: &str) -> Result<Vec<String>, String> {
    let workbook = open_workbook(bytes, file_name)?;
    let names = workbook.sheet_names().to_vec();
    if names.is_empty() {
        return Err("Nenhuma planilha encontrada no arquivo .xlsx.".into());
    }
    Ok(names)
}

/// Formata um número vindo de célula como texto estável para o parser de
/// extratos (`money`/`date` no frontend): inteiros sem parte decimal e
/// demais valores sem zeros finais espúrios vindos da representação
/// binária (ex.: `2833.51`, `-120.5`).
fn format_float(value: f64) -> String {
    if !value.is_finite() {
        return String::new();
    }
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 {
        return format!("{}", value as i64);
    }
    let fixed = format!("{value:.10}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(text) => text.clone(),
        Data::Int(value) => value.to_string(),
        Data::Float(value) => format_float(*value),
        Data::Bool(value) => {
            if *value {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        Data::DateTime(value) => match value.as_datetime() {
            Some(moment) if moment.time() == chrono::NaiveTime::MIN => {
                moment.date().format("%Y-%m-%d").to_string()
            }
            Some(moment) => moment.format("%Y-%m-%d %H:%M:%S").to_string(),
            None => format_float(value.as_f64()),
        },
        Data::DateTimeIso(text) | Data::DurationIso(text) => text.clone(),
        Data::Error(_) => "#ERRO".to_string(),
    }
}

/// Converte o intervalo usado da planilha em linhas de texto. Linhas
/// totalmente vazias são descartadas (como o CSV com linhas vazias
/// ignoradas); o limite de linhas é aplicado à altura da planilha antes
/// de qualquer conversão.
fn range_to_rows(range: &Range<Data>) -> Result<Vec<Vec<String>>, String> {
    let height = range.height();
    if height > MAX_XLSX_ROWS {
        return Err(format!(
            "A planilha tem {height} linhas; o limite é de {MAX_XLSX_ROWS} linhas (50.000)."
        ));
    }
    let mut rows: Vec<Vec<String>> = Vec::new();
    for row in range.rows() {
        let cells: Vec<String> = row.iter().map(cell_text).collect();
        if cells.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        rows.push(cells);
    }
    if rows.is_empty() {
        return Err("Nenhuma linha preenchida encontrada na planilha.".into());
    }
    Ok(rows)
}

/// Lê uma planilha (a escolhida pelo usuário ou a primeira) como linhas
/// de texto. Devolve `(nome da planilha efetiva, linhas)`.
pub fn parse_sheet(
    bytes: &[u8],
    file_name: &str,
    sheet_name: Option<&str>,
) -> Result<(String, Vec<Vec<String>>), String> {
    let mut workbook = open_workbook(bytes, file_name)?;
    let names = workbook.sheet_names().to_vec();
    if names.is_empty() {
        return Err("Nenhuma planilha encontrada no arquivo .xlsx.".into());
    }
    let chosen = sheet_name.filter(|name| !name.is_empty()).unwrap_or(&names[0]);
    if !names.iter().any(|name| name == chosen) {
        return Err(format!(
            "Planilha não encontrada: {chosen}. Planilhas disponíveis: {}.",
            names.join(", ")
        ));
    }
    let range = workbook
        .worksheet_range(chosen)
        .map_err(|_| ERR_UNREADABLE.to_string())?;
    let rows = range_to_rows(&range)?;
    Ok((chosen.to_string(), rows))
}

/// Decodifica base64 estrito (alfabeto padrão, padding correto, sem
/// espaços) já impondo o limite de 20 MiB antes de alocar o resultado.
pub fn decode_base64_limited(input: &str) -> Result<Vec<u8>, String> {
    let max_encoded = MAX_XLSX_BYTES.div_ceil(3) * 4;
    if input.len() > max_encoded {
        return Err(ERR_TOO_LARGE.into());
    }
    // O leitor anterior ignorava os bits não utilizados antes do padding.
    const DECODER: general_purpose::GeneralPurpose = general_purpose::GeneralPurpose::new(
        &alphabet::STANDARD,
        general_purpose::PAD.with_decode_allow_trailing_bits(true),
    );
    let out = DECODER.decode(input).map_err(|_| ERR_BASE64)?;
    if out.len() > MAX_XLSX_BYTES {
        return Err(ERR_TOO_LARGE.into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use calamine::Cell;
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/extrato.xlsx");

    fn expected_extrato() -> Vec<Vec<String>> {
        vec![
            vec!["Data", "Descrição", "Valor", "Observação"],
            vec!["2025-03-05", "Compra mercado", "-120.5", "doc fictício"],
            vec!["06/03/2025", "Salário fictício", "3000", ""],
            vec!["2025-03-07", "Açougue Boi Forte", "-45.99", "pix"],
        ]
        .into_iter()
        .map(|row| row.into_iter().map(str::to_string).collect())
        .collect()
    }

    #[test]
    fn fixture_lists_sheets_and_parses_first_by_default() {
        assert_eq!(
            sheet_names(FIXTURE, "extrato.xlsx").unwrap(),
            vec!["Extrato".to_string(), "Resumo".to_string()]
        );
        let (sheet, rows) = parse_sheet(FIXTURE, "extrato.xlsx", None).unwrap();
        assert_eq!(sheet, "Extrato");
        assert_eq!(rows, expected_extrato());
    }

    #[test]
    fn fixture_parses_chosen_sheet() {
        let (sheet, rows) = parse_sheet(FIXTURE, "extrato.xlsx", Some("Resumo")).unwrap();
        assert_eq!(sheet, "Resumo");
        assert_eq!(
            rows,
            vec![
                vec!["Item".to_string(), "Valor".to_string()],
                vec!["Total".to_string(), "2833.51".to_string()],
            ]
        );
    }

    #[test]
    fn xlsx_rows_match_equivalent_csv_rows() {
        // CSV equivalente ao fixture (mesmo cabeçalho/valores em texto).
        let csv = "Data;Descrição;Valor;Observação\n\
                   2025-03-05;Compra mercado;-120.5;doc fictício\n\
                   06/03/2025;Salário fictício;3000;\n\
                   2025-03-07;Açougue Boi Forte;-45.99;pix";
        let csv_rows: Vec<Vec<String>> = csv
            .lines()
            .map(|line| line.split(';').map(str::to_string).collect())
            .collect();
        let (_, rows) = parse_sheet(FIXTURE, "extrato.XLSX", None).unwrap();
        assert_eq!(rows, csv_rows);
    }

    #[test]
    fn rejects_wrong_extension_invalid_content_and_unknown_sheet() {
        assert!(parse_sheet(FIXTURE, "extrato.xlsm", None).unwrap_err().contains(".xlsx"));
        assert!(parse_sheet(FIXTURE, "extrato.csv", None).is_err());
        assert!(parse_sheet(b"isto nao e zip", "extrato.xlsx", None)
            .unwrap_err()
            .contains("conteúdo inválido"));
        assert!(parse_sheet(FIXTURE, "extrato.xlsx", Some("Inexistente"))
            .unwrap_err()
            .contains("Planilha não encontrada"));
        assert!(sheet_names(b"PK\x03\x04 lixo", "extrato.xlsx").is_err());
    }

    #[test]
    fn rejects_files_above_20_mib() {
        let big = vec![0u8; MAX_XLSX_BYTES + 1];
        assert!(parse_sheet(&big, "extrato.xlsx", None)
            .unwrap_err()
            .contains("20 MiB"));
        assert!(sheet_names(&big, "extrato.xlsx").unwrap_err().contains("20 MiB"));
    }

    #[test]
    fn row_limit_is_enforced_on_range_height() {
        let make_range = |count: u32| {
            let cells: Vec<Cell<Data>> = (0..count)
                .map(|row| Cell::new((row, 0), Data::String("x".into())))
                .collect();
            Range::from_sparse(cells).unwrap()
        };
        let err = range_to_rows(&make_range(MAX_XLSX_ROWS as u32 + 1)).unwrap_err();
        assert!(err.contains("50.000"), "{err}");
        let ok = range_to_rows(&make_range(MAX_XLSX_ROWS as u32)).unwrap();
        assert_eq!(ok.len(), MAX_XLSX_ROWS);
    }

    #[test]
    fn float_formatting_is_stable_for_statement_values() {
        assert_eq!(format_float(3000.0), "3000");
        assert_eq!(format_float(-120.5), "-120.5");
        assert_eq!(format_float(2833.51), "2833.51");
        assert_eq!(format_float(-45.99), "-45.99");
        assert_eq!(format_float(0.0), "0");
    }

    #[test]
    fn base64_decode_is_strict() {
        assert_eq!(decode_base64_limited("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64_limited("").unwrap(), b"");
        assert_eq!(decode_base64_limited("YWI=").unwrap(), b"ab");
        assert_eq!(decode_base64_limited("YQ==").unwrap(), b"a");
        assert_eq!(decode_base64_limited("YR==").unwrap(), b"a");
        assert!(decode_base64_limited("YQ=").is_err());
        assert!(decode_base64_limited("aGVsbG8").is_err());
        assert!(decode_base64_limited("aGVs bG8=").is_err());
        assert!(decode_base64_limited("aGVsbG8*").is_err());
        assert!(decode_base64_limited("YQ==YQ==").is_err());
        assert!(decode_base64_limited("====").is_err());
    }

    #[test]
    fn base64_enforces_decoded_and_encoded_limits() {
        let mut encoded = "A".repeat(MAX_XLSX_BYTES.div_ceil(3) * 4);
        assert_eq!(decode_base64_limited(&encoded).unwrap_err(), ERR_TOO_LARGE);
        encoded.pop();
        encoded.push('=');
        assert_eq!(decode_base64_limited(&encoded).unwrap().len(), MAX_XLSX_BYTES);
        encoded.push('!');
        assert_eq!(decode_base64_limited(&encoded).unwrap_err(), ERR_TOO_LARGE);
    }
}
