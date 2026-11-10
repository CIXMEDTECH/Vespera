import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link2 } from "lucide-react";
import { ADMIN_BASE } from "../../../lib/adminBase";
import { api } from "../../../lib/api";
import { useSystem } from "../../../lib/hooks";
import { useI18n } from "../../../lib/i18n";
import { dateTime } from "../../../lib/format";
import { Button, CopyButton, Field, Input, Switch, errorText, useConfirm, useToast } from "../../../components/ui";
import { Section, SettingsForm } from "./SettingsForm";

export default function SiteSettings() {
  const { t } = useI18n();
  const system = useSystem();
  const locked = system.data?.admin_path_locked ?? false;
  return (
    <SettingsForm
      title={t("Site")}
      sub={t("Name, address and who can see the panel.")}
      onSaved={(saved) => {
        // The admin UI moved: follow it, keeping the page.
        const base = `/${saved.admin_path}`;
        if (!locked && ADMIN_BASE && base !== ADMIN_BASE) window.location.assign(`${base}/settings/site`);
      }}
    >
      {(d, set) => (
        <>
          <Section title={t("Basic")}>
            <Field label={t("Site name")}>
              <Input value={d.site_name} onChange={(e) => set("site_name", e.target.value)} />
            </Field>
            <Field label={t("Site description")}>
              <Input value={d.site_description} onChange={(e) => set("site_description", e.target.value)} />
            </Field>
            <Field
              label={t("Panel URL")}
              hint={t("Used in agent install commands. Leave empty to use the address in your browser.")}
              className="sm:col-span-2"
            >
              <Input value={d.panel_url} placeholder="https://status.example.com" onChange={(e) => set("panel_url", e.target.value)} />
            </Field>
          </Section>
          <Section title={t("Noisy nodes")} sub={t("The dashboard calls out a node that keeps notifying, with a way to mute it.")}>
            <Field label={t("Notifications to count as noisy")} hint={t("0 turns this off.")}>
              <Input type="number" min={0} max={10000} value={d.noisy_threshold} onChange={(e) => set("noisy_threshold", Math.max(0, Number(e.target.value)))} />
            </Field>
            <Field label={t("Within (minutes)")}>
              <Input type="number" min={5} max={1440} value={d.noisy_window_min} onChange={(e) => set("noisy_window_min", Number(e.target.value))} />
            </Field>
          </Section>
          <Section title={t("Updates")}>
            <div className="space-y-1.5 sm:col-span-2">
              <Switch checked={d.update_check} onChange={(v) => set("update_check", v)} label={t("Check for new panel releases")} />
              <p className="text-xs text-faint">
                {t("Asks GitHub once an hour and shows a mark next to the version when a newer release is out. Nothing is installed automatically.")}
              </p>
            </div>
          </Section>
          <Section title={t("Access")}>
            <div className="space-y-1.5 sm:col-span-2">
              <Switch
                checked={d.private_site}
                onChange={(v) => {
                  set("private_site", v);
                  if (!v) set("strict_private", false);
                }}
                label={t("Private site")}
              />
              <p className="text-xs text-faint">{t("Visitors must sign in to see any page or public API.")}</p>
            </div>
            {d.private_site && (
              <div className="space-y-1.5 sm:col-span-2">
                <Switch checked={d.strict_private} onChange={(v) => set("strict_private", v)} label={t("Fully private")} />
                <p className="text-xs text-faint">
                  {t("Non-admins see only a blank login page: no site name, logo or custom code. Status pages return 404 and share links stop working until this is turned off.")}
                </p>
              </div>
            )}
            {d.private_site && !d.strict_private && <ShareLink base={d.panel_url} />}
            <Field
              label={t("Admin path")}
              hint={
                locked
                  ? t("Set by VESPERA_ADMIN_PATH: {path}", { path: system.data?.admin_path ?? "" })
                  : t("Where this admin UI lives. Once changed, /admin looks like any page that does not exist. If you forget it, run `vespera admin-path --reset` or set VESPERA_ADMIN_PATH. This keeps scanners away; your password still does the protecting.")
              }
              className="sm:col-span-2"
            >
              <div className="flex items-center gap-1.5">
                <span className="font-mono text-sm text-faint">/</span>
                <Input
                  value={d.admin_path}
                  disabled={locked}
                  spellCheck={false}
                  className="max-w-xs font-mono"
                  onChange={(e) => set("admin_path", e.target.value.toLowerCase().replace(/[^a-z0-9_-]/g, "").slice(0, 48))}
                />
              </div>
            </Field>
          </Section>
          <Section title={t("Visitors")} sub={t("What guests can see, whatever the theme.")}>
            <div className="flex flex-col items-start gap-2.5 sm:col-span-2">
              <Switch checked={d.show_billing} onChange={(v) => set("show_billing", v)} label={t("Show price and expiry to visitors")} />
              <Switch checked={d.show_traffic} onChange={(v) => set("show_traffic", v)} label={t("Show cycle traffic and limits to visitors")} />
              <Switch checked={d.public_show_ip} onChange={(v) => set("public_show_ip", v)} label={t("Show IP addresses to visitors")} />
              <div className="space-y-1">
                <Switch checked={d.visitor_info} onChange={(v) => set("visitor_info", v)} label={t("Show visitors their own IP address")} />
                <p className="text-xs text-faint">
                  {t("A small badge on the home page with the visitor's address, region and network. The address starts masked and the badge can be folded away. Nothing is stored. The network (ASN) needs the IPinfo database or an online GeoIP service.")}
                </p>
              </div>
              <div className="space-y-1">
                <Switch checked={d.card_ping_test_public} onChange={(v) => set("card_ping_test_public", v)} label={t("Let visitors run latency tests")} />
                <p className="text-xs text-faint">{t("Admins can always test. Visitors are rate limited and only see task names and results.")}</p>
              </div>
            </div>
          </Section>
        </>
      )}
    </SettingsForm>
  );
}

/** Temporary guest links for a private site. */
function ShareLink({ base }: { base: string }) {
  const { t } = useI18n();
  const toast = useToast();
  const confirm = useConfirm();
  const qc = useQueryClient();
  const share = useQuery({
    queryKey: ["share"],
    queryFn: () => api.get<{ path: string | null; expires_at: number | null }>("/api/admin/share"),
  });
  const [hours, setHours] = useState(24);
  const [busy, setBusy] = useState(false);
  const url = share.data?.path ? `${(base || window.location.origin).replace(/\/+$/, "")}${share.data.path}` : null;

  const create = async () => {
    if (url && !(await confirm({ title: t("Replace the current link?"), body: t("The current link stops working."), confirmText: t("Create") }))) return;
    setBusy(true);
    try {
      qc.setQueryData(["share"], await api.post("/api/admin/share", { hours }));
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const revoke = async () => {
    try {
      await api.del("/api/admin/share");
      qc.invalidateQueries({ queryKey: ["share"] });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <div className="space-y-3 rounded-lg border border-line bg-panel-2/40 p-4 sm:col-span-2">
      <div>
        <div className="flex items-center gap-1.5 text-sm font-medium">
          <Link2 className="size-4 text-muted" />
          {t("Temporary share link")}
        </div>
        <p className="mt-0.5 text-xs text-faint">{t("Anyone with the link sees the public pages as a guest until it expires. It never grants admin access.")}</p>
      </div>
      {url && (
        <div className="space-y-1.5">
          <div className="flex gap-2">
            <Input readOnly value={url} className="min-w-0 font-mono text-xs" onFocus={(e) => e.target.select()} />
            <CopyButton text={url} />
            <Button size="sm" variant="danger" className="h-9" onClick={revoke}>
              {t("Revoke link")}
            </Button>
          </div>
          <p className="text-xs text-faint">{t("Expires {time}", { time: dateTime(share.data!.expires_at!) })}</p>
        </div>
      )}
      <div className="flex flex-wrap items-end gap-2">
        <Field label={t("Valid for (hours)")} className="w-36">
          <Input type="number" min={1} max={2160} value={hours} onChange={(e) => setHours(Number(e.target.value))} />
        </Field>
        <Button loading={busy} onClick={create}>
          {url ? t("Create a new link") : t("Create link")}
        </Button>
      </div>
    </div>
  );
}
