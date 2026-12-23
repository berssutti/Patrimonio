import { describe, expect, it } from "vitest";
import { prepareRecord, specs } from "./recordForms";

describe("preparação dos formulários", () => {
  it("preserva o titular legado e descarta campos de empréstimo em contas comuns", () => {
    const form = {
      type: "checking",
      memberId: "m1",
      currency: " usd ",
      initialBalance: "15,50",
      loanPrincipal: "100",
      outstandingBalance: 1200,
      loanAnnualRateBps: 600,
      loanSchedule: [],
    };
    expect(prepareRecord(specs.Contas!, form)).toEqual({
      type: "checking",
      memberId: "m1",
      memberIds: ["m1"],
      currency: "USD",
      initialBalance: 1550,
    });
    expect(form.initialBalance).toBe("15,50");
    expect(form.loanPrincipal).toBe("100");
  });

  it("mantém a ordem dos titulares válidos e remove duplicatas", () => {
    const account = prepareRecord(specs.Contas!, {
      memberIds: ["m2", "", "m1", "m2", null, 5],
      memberId: "m1",
    });
    expect(account.memberIds).toEqual(["m2", "m1"]);
    expect(account.memberId).toBe("m2");
  });

  it("mantém a conta de destino só em transferências", () => {
    const form = {
      kind: "expense",
      destinationAccountId: "dest",
      tagIds: ["t1", "", "t1", null],
      memberId: "",
      amount: "4.50",
    };
    expect(prepareRecord(specs.Transações!, form)).toEqual({
      kind: "expense",
      amount: 450,
      tagIds: ["t1"],
    });
    expect(prepareRecord(specs.Transações!, { ...form, kind: "transfer" }))
      .toHaveProperty("destinationAccountId", "dest");
  });
});
