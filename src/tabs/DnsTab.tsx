import { useStore } from "../store";
import { dnsPrimary, dnsServers, type DnsPreset } from "../lib/ipc";
import { t } from "../lib/i18n";
import { changeSettings } from "../lib/settings";
import { isEmptyOrIpv4 } from "../lib/ip";
import DraftInput, { type Check } from "../components/DraftInput";
import Loading from "../components/Loading";
import Toggle from "../components/Toggle";
import Select from "../components/Select";

const PRESET_OPTIONS = [
  { value: "cloudflare", label: "Cloudflare" },
  { value: "google", label: "Google" },
  { value: "opendns", label: "OpenDNS" },
  { value: "quad9", label: "Quad9" },
  { value: "custom", label: "Custom" },
];

const SERVER: Check = { ok: isEmptyOrIpv4, error: "invalid.ip" };

export default function DnsTab() {
  const settings = useStore((s) => s.settings);
  const dnsAlive = useStore((s) => s.dnsAlive);
  const dnsRtt = useStore((s) => s.dnsRtt);

  if (!settings) return <Loading />;

  const dns = settings.dns;
  const target = dnsPrimary(settings);
  const [primary, secondary] = dnsServers(settings);

  const update = (patch: Partial<typeof dns>) =>
    changeSettings((s) => ({ dns: { ...s.dns, ...patch } }));

  // Editing a server forces the custom preset (seeding both fields from the
  // currently effective values).
  const setServer = (patch: { custom_primary?: string; custom_secondary?: string }) =>
    changeSettings((s) => {
      const [first, second] = dnsServers(s);
      return {
        dns: { ...s.dns, preset: "custom", custom_primary: first, custom_secondary: second, ...patch },
      };
    });

  return (
    <section className="tab-content">
      {/* Health */}
      <div className="tile">
        <span className="tile__label">
          <span
            className={`tab__dot ${
              dnsAlive === null ? "" : dnsAlive ? "tab__dot--ok" : "tab__dot--err"
            } dns-health__dot`}
          />
          {target ? t("dns.test").replace("{ip}", target) : "-"}
        </span>
        <span className="mono dns-health__rtt">
          {target == null
            ? "-"
            : dnsAlive === false
              ? t("dns.noReply")
              : dnsRtt != null
                ? `${dnsRtt} ms`
                : "…"}
        </span>
      </div>

      {/* One tile: toggle, preset, and the two editable DNS servers.
          A 2-column grid keeps all controls the exact same width. */}
      <div className="dns-grid">
        <div className="dns-toggle-row">
          <span className="status-line__key">{t("dns.toggle")}</span>
          <Toggle
            on={dns.apply_on_switch}
            onChange={() => update({ apply_on_switch: !dns.apply_on_switch })}
            aria-label={t("dns.toggle")}
          />
        </div>

        <span className="status-line__key">{t("dns.preset")}</span>
        <Select
          value={dns.preset}
          options={PRESET_OPTIONS}
          onChange={(v) => update({ preset: v as DnsPreset })}
        />

        <span className="status-line__key">{t("dns.primary")}</span>
        <DraftInput
          className="input mono dns-server-input"
          placeholder="1.1.1.1"
          value={primary}
          check={SERVER}
          onSave={(v) => setServer({ custom_primary: v })}
        />

        <span className="status-line__key">{t("dns.fallback")}</span>
        <DraftInput
          className="input mono dns-server-input"
          placeholder="1.0.0.1"
          value={secondary}
          check={SERVER}
          onSave={(v) => setServer({ custom_secondary: v })}
        />
      </div>
      <p className="hint">{t("dns.note")}</p>
    </section>
  );
}
