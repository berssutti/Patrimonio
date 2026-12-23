/// <reference types="vite/client" />
import { describe, expect, it } from "vitest";
import { previewPositions } from "./Positions";
const header = [
  "name",
  "accountId",
  "memberId",
  "symbol",
  "custodian",
  "assetClass",
  "currency",
  "amount",
  "date",
];
const mapping = Object.fromEntries(header.map((v, i) => [v, i]));
const row = [
  "ETF",
  "a",
  "m",
  "ABC",
  "Corretora",
  "ETF",
  "BRL",
  "100,50",
  "2026-01-01",
];
const accounts = [{ id: "a", name: "Conta" }],
  members = [{ id: "m", name: "Pessoa" }];
describe("prévia de posições", () => {
  it("converte valores e identifica posições novas e divergentes", () => {
    const [item] = previewPositions(
      [header, row],
      mapping,
      [],
      ",",
      accounts,
      members,
    );
    expect(item.status).toBe("Nova");
    expect(item.row?.amount).toBe(10050);
    expect(
      previewPositions(
        [header, row],
        mapping,
        [{ ...item.row, amount: 100 }],
        ",",
        accounts,
        members,
      )[0].status,
    ).toBe("Divergente");
  });
  it("rejeita linhas inválidas e chaves repetidas", () => {
    expect(
      previewPositions(
        [header, row, row],
        mapping,
        [],
        ",",
        accounts,
        members,
      )[1].status,
    ).toBe("Inválida");
    expect(
      previewPositions(
        [header, [...row.slice(0, 7), "100.50", row[8]]],
        mapping,
        [],
        ",",
        accounts,
        members,
      )[0].status,
    ).toBe("Inválida");
  });
  it("resolve nomes e calcula decimais com arredondamento", () => {
    const h = [...header, "quantity", "price"];
    const m = Object.fromEntries(h.map((v, i) => [v, i]));
    const r = [...row];
    r[1] = "Conta";
    r[2] = "Pessoa";
    r[7] = "";
    const result = previewPositions(
      [h, [...r, "1", "1,005"]],
      m,
      [],
      ",",
      accounts,
      members,
    )[0];
    expect(result.row?.amount).toBe(101);
    expect(result.row?.accountId).toBe("a");
    expect(
      previewPositions([h, [...r, "1", ""]], m, [], ",", accounts, members)[0]
        .status,
    ).toBe("Inválida");
    expect(
      previewPositions(
        [h, [...r, "1", "1,123456789"]],
        m,
        [],
        ",",
        accounts,
        members,
      )[0].status,
    ).toBe("Inválida");
    expect(
      previewPositions(
        [h, [...r, "1", "1"]],
        m,
        [],
        ",",
        [...accounts, { id: "b", name: "Conta" }],
        members,
      )[0].status,
    ).toBe("Inválida");
  });
});

import example from "../../docs/posicoes-exemplo.csv?raw";
import { csv } from "./parser";
it("valida as duas linhas do arquivo de homologação", () => {
  const table = csv(example);
  const columns = Object.fromEntries(table[0].map((v, i) => [v, i]));
  const result = previewPositions(
    table,
    columns,
    [],
    ",",
    [{ id: "a", name: "Corretora" }],
    [{ id: "m", name: "Ana" }],
  );
  expect(result.map((v) => v.row?.amount)).toEqual([10000, 100000]);
});
it("rejeita valor divergente e reconhece decimais equivalentes", () => {
  const h = [...header, "quantity", "price"];
  const m = Object.fromEntries(h.map((v, i) => [v, i]));
  const r = [...row];
  r[7] = "2,00";
  const input = [h, [...r, "1,00", "2,00"]];
  const first = previewPositions(input, m, [], ",", accounts, members)[0];
  expect(first.status).toBe("Nova");
  expect(
    previewPositions(
      input,
      m,
      [{ ...first.row, quantity: "1.0", price: "2.0" }],
      ",",
      accounts,
      members,
    )[0].status,
  ).toBe("Idêntica");
  r[7] = "3,00";
  expect(
    previewPositions(
      [h, [...r, "1,00", "2,00"]],
      m,
      [],
      ",",
      accounts,
      members,
    )[0].status,
  ).toBe("Inválida");
});
