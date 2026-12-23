import { describe, it, expect } from "vitest";
import { buildPreviewRows, bytesToBase64, csv, date, MAX_IMPORT_BYTES, MAX_IMPORT_ROWS, money, ofx, validateImportFile } from "./parser";
describe("importação de extratos", () => {
  it("interpreta valores brasileiros e negativos em centavos", () => {
    expect(money("-1.234,56")).toBe(-123456);
    expect(money("15.45")).toBe(1545);
  });
  it("normaliza datas brasileiras e datas OFX", () => {
    expect(date("01/02/2024")).toBe("2024-02-01");
    expect(date("20240301120000")).toBe("2024-03-01");
  });
  it("lê campos CSV entre aspas", () => {
    expect(
      csv('data,descrição,valor\n01/01/2024,"mercado, loja",12.50')[1][1],
    ).toBe("mercado, loja");
  });
  it("extrai movimentações OFX com identificador", () => {
    expect(
      ofx(
        "<BANKTRANLIST><STMTTRN><DTPOSTED>20240101<TRNAMT>-12.34<FITID>abc<MEMO>Compra</STMTTRN></BANKTRANLIST>",
      ),
    ).toEqual([
      {
        date: "2024-01-01",
        description: "Compra",
        amount: -1234,
        externalId: "abc",
      },
    ]);
  });
});
describe("validações brasileiras", () => {
  it("recusa datas impossíveis e valores ausentes", () => {
    expect(() => date("31/02/2024")).toThrow();
    expect(() => money("")).toThrow();
    expect(() => money("abc")).toThrow();
  });
  it("interpreta milhares e valores entre parênteses", () => {
    expect(money("R$ 1.234")).toBe(123400);
    expect(money("(24,80)")).toBe(-2480);
  });
});
import { decodeStatement, findDuplicates } from "./parser";
describe("conciliação", () => {
  it("detecta duplicados no lote e distingue entrada de saída", () => {
    const base = {
      date: "2024-01-01",
      description: "Pagamento",
      amount: -1234,
    };
    expect(
      findDuplicates([base, { ...base, amount: 1234 }, base], [], "a"),
    ).toEqual([null, null, "possible"]);
  });
  it("bloqueia identificadores repetidos e respeita a conta", () => {
    const rows = [
      {
        date: "2024-01-01",
        description: "Pagamento",
        amount: -10,
        externalId: "123",
      },
    ];
    expect(
      findDuplicates(rows, [{ accountId: "a", externalId: "123" }], "a"),
    ).toEqual(["id"]);
    expect(
      findDuplicates(rows, [{ accountId: "b", externalId: "123" }], "a"),
    ).toEqual([null]);
  });
  it("decodifica Windows-1252 quando o arquivo não é UTF-8", () => {
    expect(
      decodeStatement(Uint8Array.from([0x61, 0xe7, 0xe3, 0x6f]).buffer),
    ).toBe("ação");
  });
});
describe("prévia do XLSX (linhas como texto)", () => {
  it("codifica bytes em base64 também acima do bloco de leitura", () => {
    expect(bytesToBase64(new Uint8Array([104, 105]))).toBe("aGk=");
    const big = new Uint8Array(40_000).fill(97);
    expect(atob(bytesToBase64(big)).length).toBe(40_000);
  });
  it("gera as mesmas linhas para CSV e para a tabela vinda do XLSX", () => {
    const text =
      "Data;Descrição;Valor\n2025-03-05;Compra mercado;-120.5\n06/03/2025;Salário fictício;3000";
    const fromCsv = buildPreviewRows(csv(text), [0, 1, 2]);
    const rowsAsText = [
      ["Data", "Descrição", "Valor"],
      ["2025-03-05", "Compra mercado", "-120.5"],
      ["06/03/2025", "Salário fictício", "3000"],
    ];
    expect(buildPreviewRows(rowsAsText, [0, 1, 2])).toEqual(fromCsv);
    expect(fromCsv.errors).toEqual([]);
    expect(fromCsv.rows[0]).toEqual({
      date: "2025-03-05",
      description: "Compra mercado",
      amount: -12050,
    });
  });
  it("valida extensão, tamanho e vazio antes do parse (Fase 8.4)", () => {
    expect(validateImportFile("extrato.CSV", 100)).toBe("csv");
    expect(validateImportFile("extrato.ofx", 100)).toBe("ofx");
    expect(validateImportFile("extrato.XLSX", 100)).toBe("xlsx");
    expect(() => validateImportFile("boleto.pdf", 100)).toThrow(/não suportado/);
    expect(() => validateImportFile("extrato.xlsm", 100)).toThrow(/não suportado/);
    expect(() => validateImportFile("sem-extensao", 100)).toThrow(/não suportado/);
    expect(() => validateImportFile("extrato.csv", 0)).toThrow(/vazio/);
    expect(() => validateImportFile("extrato.csv", MAX_IMPORT_BYTES + 1)).toThrow(/20 MiB/);
    expect(() => csv("")).toThrow(/vazio/);
    expect(() => csv("  \n  ")).toThrow(/vazio/);
    expect(() => ofx("")).toThrow(/vazio/);
  });

  it("recusa CSV acima de 50.000 linhas", () => {
    const make = (n: number) =>
      ["data;descricao;valor", ...Array.from({ length: n }, () => "2025-01-01;Loja;-1,00")].join("\n");
    // Cabeçalho + 49.999 dados = 50.000 linhas: dentro do limite.
    expect(csv(make(MAX_IMPORT_ROWS - 1)).length).toBe(MAX_IMPORT_ROWS);
    // Uma linha a mais recusa antes de montar a prévia.
    expect(() => csv(make(MAX_IMPORT_ROWS))).toThrow(/50\.000/);
  });

  it("recusa OFX acima de 50.000 movimentações", () => {
    const block =
      "<STMTTRN><DTPOSTED>20250101<TRNAMT>-1.00<FITID>x<MEMO>Loja</STMTTRN>";
    const text = `<BANKTRANLIST>${block.repeat(MAX_IMPORT_ROWS + 1)}</BANKTRANLIST>`;
    expect(() => ofx(text)).toThrow(/50\.000/);
  });

  it("reporta erros por linha e ignora linhas vazias", () => {
    const table = [
      ["Data", "Descrição", "Valor"],
      ["2025-03-05", "Compra", "-120.5"],
      ["", "", ""],
      ["31/02/2025", "Banco", "-10"],
      ["2025-03-07", "Loja", "abc"],
    ];
    const built = buildPreviewRows(table, [0, 1, 2]);
    expect(built.rows).toEqual([
      { date: "2025-03-05", description: "Compra", amount: -12050 },
    ]);
    expect(built.errors.map((e) => e.line)).toEqual([4, 5]);
    expect(built.errors[0].message).toContain("Data inválida");
    expect(built.errors[1].message).toContain("Valor inválido");
  });
});
