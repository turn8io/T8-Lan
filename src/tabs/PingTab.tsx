import { useEffect, useMemo, useRef, useState } from "react";
import { ipc, type PingResult } from "../lib/ipc";
import { subscribe } from "../lib/events";
import { isValidIpv4 } from "../lib/ip";
import { useStore, flash } from "../store";
import { t } from "../lib/i18n";

const HISTORY = 60;

export default function PingTab() {
  const currentIp = useStore((s) => s.status?.adapter?.current_ip ?? null);
  const pingRequest = useStore((s) => s.pingRequest);
  const clearPingRequest = useStore((s) => s.clearPingRequest);
  // Start with the subnet of the active adapter ("192.168.1."), so checking
  // whether an address is free only needs the last number.
  const [target, setTarget] = useState(subnetPrefix(currentIp));
  const [running, setRunning] = useState(false);
  const [results, setResults] = useState<PingResult[]>([]);

  const open = useRef(true);

  useEffect(() => {
    open.current = true;
    const stopListening = subscribe<PingResult>("ping-result", (result) =>
      setResults((prev) => [...prev.slice(-(HISTORY - 1)), result]),
    );
    return () => {
      open.current = false;
      stopListening();
      ipc.pingStop().catch(() => {});
    };
  }, []);

  // The adapter status can arrive after this tab opened: fill the prefix then.
  useEffect(() => {
    if (!target) setTarget(subnetPrefix(currentIp));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentIp]);

  const startTarget = async (ip: string) => {
    const tgt = ip.trim();
    if (!isValidIpv4(tgt)) {
      flash(t("invalid.ip").replace("{value}", tgt), "warn");
      return;
    }
    setResults([]);
    try {
      await ipc.pingStop();
      // Het tabblad kan intussen dicht zijn; dan zou het pingen doorlopen zonder dat iemand het ziet.
      if (!open.current) return;
      await ipc.pingStart(tgt);
      setRunning(true);
    } catch (e) {
      setRunning(false);
      flash(String(e), "err");
    }
  };

  const start = () => startTarget(target);

  // "Ping this device" from the network scan: adopt the IP, start immediately.
  useEffect(() => {
    if (!pingRequest) return;
    setTarget(pingRequest.ip);
    void startTarget(pingRequest.ip);
    clearPingRequest();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pingRequest?.at]);

  const stop = async () => {
    try {
      await ipc.pingStop();
      setRunning(false);
    } catch (e) {
      flash(String(e), "err");
    }
  };

  // Geen antwoord is gewoon verlies; elke andere fout is een reden die de monteur moet zien.
  const lastError = results[results.length - 1]?.error;
  const problem = lastError && lastError !== "timeout" ? lastError : null;

  const stats = useMemo(() => computeStats(results), [results]);

  return (
    <section className="tab-content">
      <label className="field">
        <span className="field__label">{t("ping.target")}</span>
        <div className="row">
          <input
            type="text"
            className="input mono"
            value={target}
            placeholder="192.168.1.10"
            onChange={(e) => setTarget(e.target.value)}
            disabled={running}
          />
          <button
            className={running ? "btn btn--ghost" : "btn btn--primary"}
            onClick={running ? stop : start}
          >
            {running ? t("ping.stop") : t("ping.start")}
          </button>
        </div>
      </label>

      <div className="status-card">
        <Stat label={t("ping.last")} val={fmtMs(stats.last)} />
        <Stat label={t("ping.avg")} val={fmtMs(stats.avg)} />
        <Stat label={t("ping.minmax")} val={`${fmtMs(stats.min)} / ${fmtMs(stats.max)}`} />
        <Stat label={t("ping.loss")} val={`${stats.loss.toFixed(0)}%`} />
      </div>

      {problem && <p className="hint hint--err">{problem}</p>}

      <Sparkline results={results} running={running} />
    </section>
  );
}

/** "192.168.1.15" -> "192.168.1."; empty when there is no IPv4 address. */
function subnetPrefix(ip: string | null): string {
  const parts = ip?.split(".") ?? [];
  return parts.length === 4 ? parts.slice(0, 3).join(".") + "." : "";
}

function Stat({ label, val }: { label: string; val: string }) {
  return (
    <div className="status-card__row">
      <span className="status-line__key">{label}</span>
      <span className="mono ping-stat-val">{val}</span>
    </div>
  );
}

function fmtMs(v: number | null): string {
  if (v === null || Number.isNaN(v)) return "-";
  return `${Math.round(v)} ms`;
}

function computeStats(results: PingResult[]) {
  if (results.length === 0) {
    return { last: null, avg: null, min: null, max: null, loss: 0 };
  }
  const ok = results.filter((r) => r.rtt_ms !== null).map((r) => r.rtt_ms!);
  const last = results[results.length - 1].rtt_ms;
  if (ok.length === 0) return { last: null, avg: null, min: null, max: null, loss: 100 };
  const sum = ok.reduce((a, b) => a + b, 0);
  return {
    last,
    avg: sum / ok.length,
    min: Math.min(...ok),
    max: Math.max(...ok),
    loss: (1 - ok.length / results.length) * 100,
  };
}

function Sparkline({ results, running }: { results: PingResult[]; running: boolean }) {
  if (results.length < 2) {
    return (
      <div className="sparkline">
        <span className="hint">{t(running ? "ping.waiting" : "ping.idle")}</span>
      </div>
    );
  }
  const W = 380;
  const H = 60;
  const PAD = 16; // vertical inset so peaks (and the glowing dot) stay clear of the edges
  const MX = 12; // horizontal inset so the glowing newest dot stays fully visible
  const valid = results.filter((r) => r.rtt_ms !== null).map((r) => r.rtt_ms!);
  const aMax = Math.max(...valid);
  const aMin = Math.min(...valid);
  const flat = aMax - aMin < 0.5; // (near-)constant rtt → draw it centered
  const yFor = (v: number) =>
    flat ? H / 2 : PAD + (1 - (v - aMin) / (aMax - aMin)) * (H - PAD * 2);

  const n = results.length;
  const pts = results.map((r, i) => {
    const x = MX + (i / (n - 1)) * (W - 2 * MX);
    if (r.rtt_ms === null) return { x, y: H - 2, miss: true };
    return { x, y: yFor(r.rtt_ms), miss: false };
  });
  const line = pts
    .filter((p) => !p.miss)
    .map((p, i) => `${i === 0 ? "M" : "L"}${p.x.toFixed(1)} ${p.y.toFixed(1)}`)
    .join(" ");
  const lastIdx = n - 1;

  return (
    <div className="sparkline">
      <svg viewBox={`0 0 ${W} ${H}`} width="100%" height="100%" preserveAspectRatio="none">
        <path d={line} fill="none" stroke="var(--t8-yellow)" strokeWidth="1.2" opacity="0.55" />
        {pts.map((p, i) => {
          // Older points are fainter, newer ones brighter — a moving "trail".
          const trail = 0.2 + 0.8 * (i / Math.max(lastIdx, 1));
          if (p.miss) {
            return <circle key={i} cx={p.x} cy={H - 2} r="2" fill="var(--err)" opacity={trail} />;
          }
          if (i === lastIdx) {
            // newest measurement: a glowing live dot
            return (
              <circle
                key={i}
                className="spark-dot--live"
                cx={p.x}
                cy={p.y}
                r="2.6"
                fill="var(--t8-yellow)"
              />
            );
          }
          return <circle key={i} cx={p.x} cy={p.y} r="1.5" fill="var(--t8-yellow)" opacity={trail} />;
        })}
      </svg>
    </div>
  );
}
