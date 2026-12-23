export function cents(input: string) {
  const match = String(input)
    .trim()
    .match(/^(-?)(\d+)(?:[.,](\d{0,2}))?$/);
  if (!match) throw new Error("Informe um valor com até duas casas decimais.");
  const n = Number(match[1] + match[2] + (match[3] || "").padEnd(2, "0"));
  if (!Number.isSafeInteger(n)) throw new Error("Valor fora do limite.");
  return n;
}
export function localDate() {
  const d = new Date();
  return [
    d.getFullYear(),
    String(d.getMonth() + 1).padStart(2, "0"),
    String(d.getDate()).padStart(2, "0"),
  ].join("-");
}
