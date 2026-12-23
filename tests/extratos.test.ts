import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { csv, date, money, ofx } from "../src/imports/parser";
it("lê os extratos de homologação e preserva os sinais das duas contas", () => {
  const a = csv(readFileSync("tests/extratos/banco-a.csv", "utf8")).slice(1);
  const b = ofx(readFileSync("tests/extratos/banco-b.ofx", "utf8"));
  expect(a.map((r) => money(r[2]))).toEqual([-300000, -12000, 2000]);
  expect(b[0]).toMatchObject({
    date: date(a[0][0]),
    amount: 300000,
    externalId: "demo-001",
  });
});
