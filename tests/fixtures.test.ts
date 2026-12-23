import { describe, expect, it } from "vitest";
import familiaFicticia from "./fixtures/familia-ficticia.json";
import diagnosticoFicticio from "./fixtures/diagnostico-ficticio.json";
import investimentosFicticio from "./fixtures/investimentos-ficticio.json";

// Fixtures fictícias reutilizáveis (ver tests/fixtures/README.md). Estes
// testes apenas travam a estrutura/validade mínima para o domínio atual;
// os totais em centavos são conferidos no Rust (vault.rs), que carrega os
// mesmos arquivos JSON.

type Doc = Record<string, any>;

const docs: Record<string, Doc> = {
  familia: familiaFicticia as Doc,
  diagnostico: diagnosticoFicticio as Doc,
  investimentos: investimentosFicticio as Doc,
};

function transactions(doc: Doc): Doc[] {
  return doc.transactions ?? [];
}

describe("fixtures fictícias reutilizáveis", () => {
  it("não contêm segredos nem dados reais", () => {
    for (const [name, doc] of Object.entries(docs)) {
      const raw = JSON.stringify(doc).toLowerCase();
      for (const segredo of ["pinhash", "password", "api_key", "apikey", "secret", "token"]) {
        expect(raw, `${name}:${segredo}`).not.toContain(segredo);
      }
      expect(doc.name).toContain("Fictí");
    }
  });

  it("família fictícia cobre perfis, visibilidades, aportes e passivo vinculado", () => {
    const doc = docs.familia;
    expect(doc.members).toHaveLength(2);
    expect(doc.users.map((u: Doc) => u.role)).toEqual(["owner", "adult"]);
    const visibilities = new Set(doc.accounts.map((a: Doc) => a.visibility));
    expect(visibilities.has("private")).toBe(true);
    expect(visibilities.has("joint")).toBe(true);
    const kinds = new Set(transactions(doc).map((t) => t.kind));
    expect(kinds.has("income")).toBe(true);
    expect(kinds.has("expense")).toBe(true);
    expect(kinds.has("transfer")).toBe(true);
    const contributions = doc.goalContributions.reduce(
      (sum: number, c: Doc) => sum + c.amount,
      0,
    );
    expect(contributions).toBe(30_000);
    const liability = doc.assets.find((a: Doc) => a.kind === "liability");
    expect(liability.assetId).toBeTruthy();
    expect(
      doc.assets.some(
        (a: Doc) => a.kind === "asset" && a.id === liability.assetId,
      ),
    ).toBe(true);
  });

  it("diagnóstico fictício tem 3 meses de receita/despesa, reserva e fatura aberta", () => {
    const doc = docs.diagnostico;
    const incomeMonths = new Set(
      transactions(doc)
        .filter((t) => t.kind === "income")
        .map((t) => t.date.slice(0, 7)),
    );
    expect(incomeMonths.size).toBe(3);
    expect(doc.goals.map((g: Doc) => g.name).join(" ")).toContain("Reserva");
    expect(doc.goals.map((g: Doc) => g.name).join(" ")).toContain("Imóvel");
    expect(doc.recurrences).toHaveLength(1);
    expect(doc.investments).toHaveLength(1);
    expect(doc.assets.some((a: Doc) => a.kind === "liability")).toBe(true);
    // Valores monetários inteiros em centavos.
    for (const tx of transactions(doc)) {
      expect(Number.isInteger(tx.amount)).toBe(true);
      expect(tx.date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    }
  });

  it("investimentos fictícios misturam BRL/USD com câmbio, preço e valorizações", () => {
    const doc = docs.investimentos;
    const currencies = new Set(doc.investments.map((i: Doc) => i.currency));
    expect(currencies.has("BRL")).toBe(true);
    expect(currencies.has("USD")).toBe(true);
    expect(doc.rates.filter((r: Doc) => r.currency === "USD")).toHaveLength(2);
    expect(doc.prices).toHaveLength(1);
    const tesouro = doc.investmentValuations
      .filter((v: Doc) => v.investmentId === "inv-tesouro-ficticio")
      .map((v: Doc) => v.amount);
    expect(tesouro).toEqual([100_000, 110_000]);
    for (const inv of doc.investments) {
      expect(Number.isInteger(inv.amount)).toBe(true);
    }
  });
});
