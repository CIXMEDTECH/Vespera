import { useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { api, type Settings } from "../../../lib/api";
import { useI18n } from "../../../lib/i18n";
import { Button, Card, CardHeader, Spinner, errorText, useToast } from "../../../components/ui";
import { PageHeader } from "../AdminLayout";

export type Setter = <K extends keyof Settings>(k: K, v: Settings[K]) => void;

/** A card with a two-column field grid. */
export function Section({ title, sub, children, right }: { title: ReactNode; sub?: ReactNode; children: ReactNode; right?: ReactNode }) {
  return (
    <Card>
      <CardHeader title={title} sub={sub} right={right} />
      <div className="grid gap-4 p-5 sm:grid-cols-2">{children}</div>
    </Card>
  );
}

/**
 * One settings sub-page. Every page edits its part of the same settings
 * object, so each keeps its own draft, saved with the button, ⌘S / Ctrl+S or
 * the floating bar that appears on changes.
 */
export function SettingsForm({
  title,
  sub,
  children,
  onSaved,
}: {
  title: string;
  sub?: string;
  children: (d: Settings, set: Setter) => ReactNode;
  /** After a save went through, with what was saved. */
  onSaved?: (saved: Settings) => void;
}) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const settings = useQuery({ queryKey: ["settings"], queryFn: () => api.get<Settings>("/api/admin/settings") });
  const [d, setD] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (settings.data) setD(settings.data);
  }, [settings.data]);
  const saveRef = useRef<(() => void) | null>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        saveRef.current?.();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (!d)
    return (
      <div className="flex justify-center py-20">
        <Spinner />
      </div>
    );

  const set: Setter = (k, v) => setD((cur) => (cur ? { ...cur, [k]: v } : cur));
  const dirty = JSON.stringify(d) !== JSON.stringify(settings.data);
  const save = async () => {
    setBusy(true);
    try {
      await api.put("/api/admin/settings", d);
      toast(t("Saved"));
      await qc.invalidateQueries({ queryKey: ["settings"] });
      qc.invalidateQueries({ queryKey: ["site"] });
      qc.invalidateQueries({ queryKey: ["geoip"] });
      qc.invalidateQueries({ queryKey: ["plugin-market"] });
      setTimeout(() => qc.invalidateQueries({ queryKey: ["agent-release"] }), 3000);
      onSaved?.(d);
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  saveRef.current = dirty && !busy ? save : null;

  return (
    <>
      <PageHeader
        title={title}
        sub={sub}
        right={
          <Button variant="primary" loading={busy} onClick={save} disabled={!dirty}>
            {t("Save")}
          </Button>
        }
      />
      <div className="space-y-4">{children(d, set)}</div>
      <AnimatePresence>
        {dirty && (
          <motion.div
            initial={{ y: 80, opacity: 0 }}
            animate={{ y: 0, opacity: 1 }}
            exit={{ y: 80, opacity: 0 }}
            transition={{ type: "spring", stiffness: 420, damping: 34 }}
            className="fixed inset-x-0 bottom-4 z-40 flex justify-center px-4 lg:pl-60"
          >
            <div className="flex items-center gap-3 rounded-xl border border-line bg-panel/95 py-2 pr-2 pl-4 shadow-xl backdrop-blur">
              <span className="text-sm text-muted">{t("You have unsaved changes")}</span>
              <Button size="sm" variant="ghost" onClick={() => settings.data && setD(settings.data)}>
                {t("Discard")}
              </Button>
              <Button size="sm" variant="primary" loading={busy} onClick={save}>
                {t("Save")}
                <kbd className="ml-1 hidden rounded border border-accent-fg/30 px-1 font-sans text-[10px] opacity-80 sm:inline">
                  {navigator.platform.toLowerCase().includes("mac") ? "⌘S" : "Ctrl+S"}
                </kbd>
              </Button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

export function Row({ k, v }: { k: string; v: ReactNode }) {
  return (
    <div className="flex justify-between gap-3">
      <dt className="shrink-0 text-muted">{k}</dt>
      <dd className="truncate text-right">{v}</dd>
    </div>
  );
}
