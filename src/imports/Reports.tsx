import { reportTotals } from "./reportTotals";
import { useEffect, useRef, useState } from "react";
import {
  ArrowDownLeft,
  ArrowUpRight,
  ChartPie,
  Download,
  PiggyBank,
  TrendingUp,
} from "lucide-react";
import * as echarts from "echarts/core";
import { PieChart, LineChart } from "echarts/charts";
import {
  GridComponent,
  TooltipComponent,
  LegendComponent,
} from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";
echarts.use([
  PieChart,
  LineChart,
  GridComponent,
  TooltipComponent,
  LegendComponent,
  CanvasRenderer,
]);
import Papa from "papaparse";
import { call } from "../api";
import { EmptyState, Money, ProgressBar, cx } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";
import "./imports.css";

const format = (v: number) =>
  (v / 100).toLocaleString("pt-BR", { style: "currency", currency: "BRL" });

/** Valor em centavos => "R$ 1,2 mil" para caber nos eixos. */
function formatCompact(v: number): string {
  const reais = Math.abs(Number(v) || 0) / 100;
  if (reais >= 1000) {
    const mil = (reais / 1000).toFixed(1).replace(".", ",").replace(",0", "");
    return `${Number(v) < 0 ? "−" : ""}R$ ${mil} mil`;
  }
  return format(Number(v) || 0);
}

function chartPalette(themeKey: string) {
  const dark = themeKey === "dark";
  let text = dark ? "#e6f0ea" : "#142e27";
  let muted = dark ? "#a3bbaf" : "#5f7469";
  let grid = dark ? "rgba(230, 240, 234, 0.12)" : "#e2ebe5";
  let borderStrong = dark ? "#3d584a" : "#cfddd3";
  let surface = dark ? "#182a24" : "#ffffff";
  if (typeof window !== "undefined") {
    const style = window.getComputedStyle(document.documentElement);
    text = style.getPropertyValue("--text").trim() || text;
    muted = style.getPropertyValue("--text-3").trim() || muted;
    grid = style.getPropertyValue("--border").trim() || grid;
    borderStrong =
      style.getPropertyValue("--border-strong").trim() || borderStrong;
    surface = style.getPropertyValue("--surface").trim() || surface;
  }
  return {
    text,
    muted,
    grid,
    borderStrong,
    surface,
    income: dark ? "#5da477" : "#1b6b50",
    expense: dark ? "#dca189" : "#b4693f",
    pie: dark
      ? [
          "#5da477",
          "#dca189",
          "#8fce9f",
          "#e3ac7a",
          "#c5e98b",
          "#2f8762",
          "#a3c585",
        ]
      : [
          "#1b6b50",
          "#5da477",
          "#dca189",
          "#c27d3a",
          "#2b8052",
          "#e0b184",
          "#7ba05b",
        ],
  };
}

export default function Reports({
  state,
}: {
  state: any;
  execute: (action: any) => Promise<void>;
}) {
  const [from, setFrom] = useState(""),
    [until, setUntil] = useState(""),
    [account, setAccount] = useState(""),
    [category, setCategory] = useState(""),
    [tag, setTag] = useState(""),
    [themeKey, setThemeKey] = useState(
      () =>
        (typeof document !== "undefined" &&
          document.documentElement.dataset.theme) ||
        "light",
    );
  const chart = useRef<HTMLDivElement>(null),
    evolution = useRef<HTMLDivElement>(null);
  const snackbar = useSnackbar();
  const transactions = (state.transactions || []).filter(
    (t: any) =>
      t.status !== "planned" &&
      t.status !== "cancelled" &&
      (!state.asOf || t.date <= state.asOf) &&
      (!from || t.date >= from) &&
      (!until || t.date <= until) &&
      (!account ||
        t.accountId === account ||
        t.destinationAccountId === account) &&
      (!category || t.categoryId === category) &&
      (!tag ||
        (Array.isArray(t.tagIds) && t.tagIds.includes(tag))),
  );
  const { income, expense, partial, months, sums } = reportTotals(
    transactions,
    state.categories || [],
  );
  const expenseEntries = Object.entries(sums)
    .filter(([, v]) => v > 0)
    .sort((a, b) => b[1] - a[1]);
  const creditEntries = Object.entries(sums).filter(([, v]) => v < 0);
  const maxExpense = expenseEntries[0]?.[1] || 1;
  const hasFilters = Boolean(from || until || account || category || tag);
  const result = income - expense;

  // Mantém os gráficos legíveis nas duas aparências.
  useEffect(() => {
    const root = document.documentElement;
    const sync = () => setThemeKey(root.dataset.theme || "light");
    sync();
    if (typeof MutationObserver === "undefined") return;
    const observer = new MutationObserver(sync);
    observer.observe(root, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (!chart.current) return;
    const palette = chartPalette(themeKey);
    const reduced =
      document.documentElement.dataset.motion === "reduced" ||
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    const instance = echarts.init(chart.current);
    instance.setOption({
      animationDuration: reduced ? 0 : 600,
      tooltip: {
        trigger: "item",
        renderMode: "richText",
        formatter: (p: any) => `${p.name}: ${format(p.value)}`,
        textStyle: { color: palette.text },
        backgroundColor: palette.surface,
        borderColor: palette.borderStrong,
      },
      legend: {
        bottom: 0,
        type: "scroll",
        textStyle: { color: palette.muted },
      },
      series: [
        {
          type: "pie",
          radius: ["45%", "72%"],
          center: ["50%", "44%"],
          data: Object.entries(sums)
            .filter(([, v]) => v > 0)
            .map(([name, value]) => ({ name, value })),
          itemStyle: {
            color: (params: any) =>
              palette.pie[params.dataIndex % palette.pie.length],
            borderColor: palette.surface,
            borderWidth: 2,
          },
          label: { show: false },
          labelLine: { show: false },
          emphasis: { scale: true, label: { show: false } },
        },
      ],
    });
    const resize = () => instance.resize();
    window.addEventListener("resize", resize);
    let observer: ResizeObserver | undefined;
    if (typeof ResizeObserver !== "undefined" && chart.current.parentElement) {
      observer = new ResizeObserver(resize);
      observer.observe(chart.current.parentElement);
    }
    return () => {
      window.removeEventListener("resize", resize);
      observer?.disconnect();
      instance.dispose();
    };
  }, [JSON.stringify(sums), themeKey]);

  useEffect(() => {
    if (!evolution.current) return;
    const palette = chartPalette(themeKey);
    const reduced =
      document.documentElement.dataset.motion === "reduced" ||
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    const keys = Object.keys(months).sort();
    const instance = echarts.init(evolution.current);
    instance.setOption({
      animationDuration: reduced ? 0 : 600,
      tooltip: {
        trigger: "axis",
        valueFormatter: (v: any) => format(Number(v)),
        textStyle: { color: palette.text },
        backgroundColor: palette.surface,
        borderColor: palette.borderStrong,
      },
      legend: {
        top: 0,
        right: 0,
        textStyle: { color: palette.muted },
      },
      grid: { left: 8, right: 12, top: 40, bottom: 8, containLabel: true },
      xAxis: {
        type: "category",
        data: keys,
        axisLabel: {
          color: palette.muted,
          rotate: keys.length > 6 ? 30 : 0,
          hideOverlap: true,
        },
        axisLine: { lineStyle: { color: palette.borderStrong } },
        axisTick: { show: false },
      },
      yAxis: {
        type: "value",
        splitLine: { lineStyle: { color: palette.grid } },
        axisLabel: {
          color: palette.muted,
          formatter: (v: number) => formatCompact(Number(v)),
        },
      },
      series: [
        {
          name: "Receitas",
          type: "line",
          data: keys.map((k) => months[k].income),
          color: palette.income,
          lineStyle: { color: palette.income, width: 2.5 },
          itemStyle: { color: palette.income },
          showSymbol: keys.length <= 12,
        },
        {
          name: "Despesas",
          type: "line",
          data: keys.map((k) => months[k].expense),
          color: palette.expense,
          lineStyle: { color: palette.expense, width: 2.5 },
          itemStyle: { color: palette.expense },
          showSymbol: keys.length <= 12,
        },
      ],
    });
    const resize = () => instance.resize();
    window.addEventListener("resize", resize);
    let observer: ResizeObserver | undefined;
    if (
      typeof ResizeObserver !== "undefined" &&
      evolution.current.parentElement
    ) {
      observer = new ResizeObserver(resize);
      observer.observe(evolution.current.parentElement);
    }
    return () => {
      window.removeEventListener("resize", resize);
      observer?.disconnect();
      instance.dispose();
    };
  }, [JSON.stringify(months), themeKey]);

  async function exportCsv() {
    const data = transactions.map((t: any) => ({
      Data: t.date,
      Descrição: t.description,
      Tipo: t.kind,
      Valor: (t.amount / 100).toFixed(2),
      Moeda:
        (state.accounts || []).find((a: any) => a.id === t.accountId)
          ?.currency || "BRL",
      "Valor BRL": t.amountBrl == null ? "" : (t.amountBrl / 100).toFixed(2),
      Conta:
        (state.accounts || []).find((a: any) => a.id === t.accountId)?.name ||
        "",
      Categoria:
        (state.categories || []).find((c: any) => c.id === t.categoryId)
          ?.name || "",
      Tags: (Array.isArray(t.tagIds) ? t.tagIds : [])
        .map(
          (tagId: string) =>
            (state.tags || []).find((tagItem: any) => tagItem.id === tagId)
              ?.name,
        )
        .filter(Boolean)
        .join("; "),
    }));
    const token = snackbar.getSessionToken();
    try {
      await call("export_csv", {
        csv: "\ufeff" + Papa.unparse(data, { escapeFormulae: true }),
      });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Relatório exportado em CSV.", {
          key: "imports.reports.export",
        });
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível exportar o relatório.", {
          key: "imports.reports.export",
        });
      }
    }
  }

  function clearFilters() {
    setFrom("");
    setUntil("");
    setAccount("");
    setCategory("");
    setTag("");
  }

  return (
    <div className="reports-stack">
      <section className="card imports-enter" aria-label="Filtros do relatório">
        <div className="panel-head">
          <div>
            <h2>Filtros</h2>
            <p className="subtitle">Resumo das movimentações registradas.</p>
          </div>
          <div className="heading-actions">
            {hasFilters && (
              <button
                type="button"
                className="button ghost small"
                onClick={clearFilters}
              >
                Limpar filtros
              </button>
            )}
            <button type="button" className="button" onClick={exportCsv}>
              <Download size={16} aria-hidden="true" />
              <span>Exportar transações em CSV</span>
            </button>
          </div>
        </div>
        <div className="reports-filters-grid">
          <label className="field">
            <span>De</span>
            <input
              type="date"
              value={from}
              onChange={(e) => setFrom(e.target.value)}
            />
          </label>
          <label className="field">
            <span>Até</span>
            <input
              type="date"
              value={until}
              onChange={(e) => setUntil(e.target.value)}
            />
          </label>
          <label className="field">
            <span>Conta</span>
            <select
              value={account}
              onChange={(e) => setAccount(e.target.value)}
            >
              <option value="">Todas</option>
              {(state.accounts || []).map((a: any) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </select>
          </label>
          <label className="field">
            <span>Categoria</span>
            <select
              value={category}
              onChange={(e) => setCategory(e.target.value)}
            >
              <option value="">Todas</option>
              {(state.categories || []).map((a: any) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </select>
          </label>
          <label className="field">
            <span>Tag</span>
            <select
              aria-label="Filtrar por tag"
              value={tag}
              onChange={(e) => setTag(e.target.value)}
            >
              <option value="">Todas</option>
              {(state.tags || []).map((a: any) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </select>
          </label>
        </div>
      </section>

      {partial && (
        <Alert
          variant="warning"
          message="Totais parciais: faltam cotações para algumas movimentações."
        />
      )}

      <div className="cards reports-summary">
        <div className="card metric-card--positive">
          <div className="metric-label">
            <span className="metric-icon" aria-hidden="true">
              <ArrowDownLeft size={16} />
            </span>
            Receitas
          </div>
          <div className="metric-value">
            <Money value={income} />
          </div>
        </div>
        <div className="card metric-card--negative">
          <div className="metric-label">
            <span className="metric-icon" aria-hidden="true">
              <ArrowUpRight size={16} />
            </span>
            Despesas
          </div>
          <div className="metric-value">
            <Money value={expense} />
          </div>
        </div>
        <div
          className={cx(
            "card",
            result >= 0 ? "metric-card--positive" : "metric-card--negative",
          )}
        >
          <div className="metric-label">
            <span className="metric-icon" aria-hidden="true">
              <PiggyBank size={16} />
            </span>
            Resultado
          </div>
          <div className="metric-value">
            <Money value={result} sign />
          </div>
        </div>
      </div>

      <div className="reports-charts">
        <section
          className="card imports-enter"
          style={{ animationDelay: "40ms" }}
          aria-label="Despesas líquidas por categoria"
        >
          <div className="panel-head">
            <div>
              <h2>Despesas líquidas por categoria</h2>
              <p className="subtitle">
                Onde o dinheiro saiu no período selecionado.
              </p>
            </div>
            <span className="metric-icon" aria-hidden="true">
              <ChartPie size={17} />
            </span>
          </div>
          {expenseEntries.length > 0 ? (
            <>
              <div className="reports-category-list">
                {expenseEntries.map(([name, v]) => (
                  <div key={name} className="reports-category-row">
                    <div className="reports-category-head">
                      <span className="reports-category-name" title={name}>
                        {name}
                      </span>
                      <Money value={v} />
                    </div>
                    <ProgressBar
                      value={v}
                      max={maxExpense}
                      label={`Despesa líquida em ${name}`}
                      tone="positive"
                    />
                  </div>
                ))}
              </div>
              <div
                ref={chart}
                className="reports-chart chart-sensitive"
                role="img"
                aria-label="Gráfico de despesas líquidas por categoria"
              />
            </>
          ) : (
            <EmptyState
              icon={<ChartPie size={22} aria-hidden="true" />}
              title="Nenhuma despesa líquida no período"
            >
              Nenhuma categoria com despesa líquida positiva no período.
            </EmptyState>
          )}
          {creditEntries.map(([name, v]) => (
            <p key={name} className="reports-category-credits">
              {name} · Créditos líquidos de <Money value={-v} />
            </p>
          ))}
        </section>

        <section
          className="card imports-enter"
          style={{ animationDelay: "80ms" }}
          aria-label="Evolução mensal"
        >
          <div className="panel-head">
            <div>
              <h2>Evolução mensal</h2>
              <p className="subtitle">Receitas e despesas mês a mês.</p>
            </div>
            <span className="metric-icon" aria-hidden="true">
              <TrendingUp size={17} />
            </span>
          </div>
          {Object.keys(months).length ? (
            <div
              ref={evolution}
              className="reports-chart chart-sensitive"
              role="img"
              aria-label="Gráfico de evolução mensal de receitas e despesas"
            />
          ) : (
            <EmptyState
              icon={<TrendingUp size={22} aria-hidden="true" />}
              title="Nenhuma movimentação no período."
            >
              Ajuste os filtros ou registre movimentações para ver a evolução.
            </EmptyState>
          )}
        </section>
      </div>
    </div>
  );
}
