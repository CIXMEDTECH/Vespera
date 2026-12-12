import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { ArrowLeft, ArrowRight, Check, Database, Globe, KeyRound, Sparkles, Timer } from "lucide-react";
import { api, type Retention, type SetupInfo, type StorageCfg } from "../../lib/api";
import { useI18n } from "../../lib/i18n";
import { Logo, ThemeLangButtons } from "../../components/TopBar";
import { Button, Field, Input, Switch, cx, errorText, useToast } from "../../components/ui";
import { LockedNote, StoragePicker, describeStorage } from "./StorageForms";
import { BucketFields, METRIC_DEFS, retentionSummary } from "./Retention";

const STEPS = [
  { title: "Welcome", icon: Sparkles },
  { title: "Monitoring data", icon: Database },
  { title: "Data retention", icon: Timer },
  { title: "Site", icon: Globe },
  { title: "Done", icon: Check },
] as const;

/** First-run wizard, shown after the first sign-in until completed. */
export default function Setup({ info }: { info: SetupInfo }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const toast = useToast();
  const [step, setStep] = useState(0);
  const [dir, setDir] = useState(1);
  const [password, setPassword] = useState("");
  const [password2, setPassword2] = useState("");
  const [storage, setStorage] = useState<StorageCfg>(info.storage);
  const [retention, setRetention] = useState<Retention>(info.retention);
  const [siteName, setSiteName] = useState(info.site_name);
  const [panelUrl, setPanelUrl] = useState(info.panel_url || location.origin);
  const [privateSite, setPrivateSite] = useState(info.private_site);
  const [busy, setBusy] = useState(false);
  const [finished, setFinished] = useState(false);

  const pwError =
    password && password.length < 8
      ? t("At least 8 characters")
      : password && password2 && password !== password2
        ? t("Passwords do not match")
        : "";
  const canNext = [
    !pwError && (!password || password === password2),
    storage.kind === "sqlite" ? !!storage.path.trim() : /^postgres(ql)?:\/\/.+/.test(storage.url.trim()),
    true,
    !!siteName.trim(),
    true,
  ][step];

  const go = (to: number) => {
    setDir(to > step ? 1 : -1);
    setStep(to);
  };

  const finish = async () => {
    setBusy(true);
    try {
      await api.post("/api/admin/setup", {
        // Only a changed choice is sent: the current one comes back with its password hidden.
        storage: info.locked || JSON.stringify(storage) === JSON.stringify(info.storage) ? null : storage,
        retention,
        site_name: siteName,
        panel_url: panelUrl,
        private_site: privateSite,
        new_password: password || null,
      });
      setFinished(true);
      setTimeout(() => {
        qc.invalidateQueries({ queryKey: ["setup"] });
        qc.invalidateQueries({ queryKey: ["site"] });
        qc.invalidateQueries({ queryKey: ["settings"] });
      }, 1100);
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex min-h-screen flex-col">
      <header className="flex h-14 items-center gap-2.5 px-4 sm:px-6">
        <Logo />
        <span className="text-sm font-semibold">Vespera</span>
        <div className="ml-auto flex gap-2">
          <ThemeLangButtons />
        </div>
      </header>
      <main className="flex flex-1 items-start justify-center px-4 pt-4 pb-16 sm:items-center sm:pt-0">
        <div className="w-full max-w-2xl">
          <Stepper step={step} />
          <motion.div layout className="setup-glass relative mt-6 overflow-hidden rounded-2xl border border-line bg-panel shadow-sm">
            <AnimatePresence mode="popLayout" initial={false} custom={dir}>
              <motion.div
                key={finished ? "finished" : step}
                custom={dir}
                variants={{
                  enter: (d: number) => ({ opacity: 0, x: d * 40 }),
                  center: { opacity: 1, x: 0 },
                  exit: (d: number) => ({ opacity: 0, x: d * -40 }),
                }}
                initial="enter"
                animate="center"
                exit="exit"
                transition={{ type: "spring", stiffness: 380, damping: 36 }}
                className="p-6 sm:p-8"
              >
                {finished ? (
                  <Finished />
                ) : step === 0 ? (
                  <StepBody title={t("Welcome to Vespera")} sub={t("A few choices before you start. Everything can be changed later in Settings.")}>
                    <div className="flex items-start gap-2.5 rounded-lg border border-warn/25 bg-warn/5 px-3.5 py-3 text-xs text-muted">
                      <KeyRound className="mt-px size-4 shrink-0 text-warn" />
                      {t("You signed in with a generated password. Set your own now (recommended), or leave it empty to keep it.")}
                    </div>
                    <div className="grid gap-3 sm:grid-cols-2">
                      <Field label={t("New password")}>
                        <Input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="new-password" />
                      </Field>
                      <Field label={t("Repeat password")}>
                        <Input type="password" value={password2} onChange={(e) => setPassword2(e.target.value)} autoComplete="new-password" />
                      </Field>
                    </div>
                    {pwError && <p className="text-xs text-bad">{pwError}</p>}
                  </StepBody>
                ) : step === 1 ? (
                  <StepBody
                    title={t("Where should monitoring data go?")}
                    sub={t("CPU, memory, traffic, latency and SSH history. Users, nodes and settings always stay in local SQLite.")}
                  >
                    {info.locked ? (
                      <>
                        <div className="rounded-lg border border-line bg-panel-2 px-3.5 py-2.5 font-mono text-xs">{describeStorage(info.storage)}</div>
                        <LockedNote />
                      </>
                    ) : (
                      <StoragePicker value={storage} onChange={setStorage} />
                    )}
                  </StepBody>
                ) : step === 2 ? (
                  <StepBody title={t("How long to keep history?")} sub={t("Older data is removed automatically. Longer retention needs more disk space.")}>
                    <BucketFields value={retention} onChange={setRetention} />
                    <Field
                      label={t("Daily data of every metric (days)")}
                      hint={t("Each metric can be set on its own later under System → Database. 0 stops keeping daily data.")}
                    >
                      <Input
                        type="number"
                        min={0}
                        max={3650}
                        value={Math.max(...METRIC_DEFS.map((m) => retention.metric_days[m.key] ?? 0))}
                        onChange={(e) => {
                          const d = Math.max(0, Math.floor(Number(e.target.value) || 0));
                          setRetention({ ...retention, metric_days: Object.fromEntries(METRIC_DEFS.map((m) => [m.key, d])) });
                        }}
                        className="w-32 font-mono"
                      />
                    </Field>
                  </StepBody>
                ) : step === 3 ? (
                  <StepBody title={t("Your site")}>
                    <Field label={t("Site name")}>
                      <Input value={siteName} onChange={(e) => setSiteName(e.target.value)} />
                    </Field>
                    <Field label={t("Panel URL")} hint={t("Used in agent install commands. Leave empty to use the address in your browser.")}>
                      <Input value={panelUrl} onChange={(e) => setPanelUrl(e.target.value)} placeholder="https://status.example.com" />
                    </Field>
                    <div className="space-y-1.5">
                      <Switch checked={privateSite} onChange={setPrivateSite} label={t("Private site")} />
                      <p className="text-xs text-faint">{t("Visitors must sign in to see any page or public API.")}</p>
                    </div>
                  </StepBody>
                ) : (
                  <StepBody title={t("Ready to go")} sub={t("Review your choices.")}>
                    <dl className="divide-y divide-line rounded-lg border border-line text-sm">
                      <Summary k={t("Admin password")} v={password ? t("Will be changed") : t("Unchanged")} onEdit={() => go(0)} />
                      <Summary k={t("Monitoring data")} v={describeStorage(info.locked ? info.storage : storage)} onEdit={() => go(1)} mono />
                      <Summary
                        k={t("Data retention")}
                        v={retentionSummary(retention, t)}
                        onEdit={() => go(2)}
                      />
                      <Summary k={t("Site name")} v={siteName} onEdit={() => go(3)} />
                      <Summary k={t("Panel URL")} v={panelUrl || "—"} onEdit={() => go(3)} mono />
                      <Summary k={t("Private site")} v={privateSite ? t("Yes") : t("No")} onEdit={() => go(3)} />
                    </dl>
                  </StepBody>
                )}
              </motion.div>
            </AnimatePresence>
            {!finished && (
              <div className="flex items-center gap-2.5 border-t border-line bg-panel-2/60 px-6 py-3.5 sm:px-8">
                {step > 0 && (
                  <Button variant="ghost" onClick={() => go(step - 1)}>
                    <ArrowLeft className="size-4" />
                    {t("Back")}
                  </Button>
                )}
                <div className="ml-auto">
                  {step < STEPS.length - 1 ? (
                    <Button variant="primary" disabled={!canNext} onClick={() => go(step + 1)}>
                      {t("Next")}
                      <ArrowRight className="size-4" />
                    </Button>
                  ) : (
                    <Button variant="primary" loading={busy} onClick={finish}>
                      <Check className="size-4" />
                      {t("Finish setup")}
                    </Button>
                  )}
                </div>
              </div>
            )}
          </motion.div>
        </div>
      </main>
    </div>
  );
}

function Stepper({ step }: { step: number }) {
  const { t } = useI18n();
  return (
    <ol className="flex items-center gap-1.5 sm:gap-2">
      {STEPS.map((s, i) => (
        <li key={s.title} className="flex flex-1 items-center gap-1.5 sm:gap-2">
          <motion.span
            animate={{ scale: i === step ? 1.08 : 1 }}
            className={cx(
              "inline-flex size-7 shrink-0 items-center justify-center rounded-full border text-xs transition-colors duration-300",
              i < step ? "border-accent bg-accent text-accent-fg" : i === step ? "border-accent text-accent" : "border-line text-faint",
            )}
          >
            {i < step ? <Check className="size-3.5" /> : <s.icon className="size-3.5" />}
          </motion.span>
          <span className={cx("hidden text-xs whitespace-nowrap md:inline", i === step ? "font-medium text-fg" : "text-faint")}>
            {t(s.title)}
          </span>
          {i < STEPS.length - 1 && (
            <span className="relative h-px flex-1 overflow-hidden bg-line">
              <motion.span
                className="absolute inset-0 origin-left bg-accent"
                initial={false}
                animate={{ scaleX: i < step ? 1 : 0 }}
                transition={{ duration: 0.35, ease: "easeOut" }}
              />
            </span>
          )}
        </li>
      ))}
    </ol>
  );
}

function StepBody({ title, sub, children }: { title: string; sub?: string; children: React.ReactNode }) {
  return (
    <div>
      <h1 className="text-lg font-semibold tracking-tight">{title}</h1>
      {sub && <p className="mt-1 text-sm text-muted">{sub}</p>}
      <div className="mt-5 space-y-4">{children}</div>
    </div>
  );
}

function Summary({ k, v, onEdit, mono }: { k: string; v: string; onEdit: () => void; mono?: boolean }) {
  const { t } = useI18n();
  return (
    <div className="flex items-center gap-3 px-3.5 py-2.5">
      <dt className="w-28 shrink-0 text-xs text-muted">{k}</dt>
      <dd className={cx("min-w-0 flex-1 truncate", mono && "font-mono text-xs")}>{v}</dd>
      <button type="button" onClick={onEdit} className="text-xs text-accent hover:underline">
        {t("Edit")}
      </button>
    </div>
  );
}

function Finished() {
  const { t } = useI18n();
  return (
    <div className="flex flex-col items-center py-8 text-center">
      <motion.span
        initial={{ scale: 0, rotate: -30 }}
        animate={{ scale: 1, rotate: 0 }}
        transition={{ type: "spring", stiffness: 300, damping: 15 }}
        className="inline-flex size-14 items-center justify-center rounded-full bg-ok/15 text-ok"
      >
        <Check className="size-7" strokeWidth={2.5} />
      </motion.span>
      <h1 className="mt-4 text-lg font-semibold">{t("All set")}</h1>
      <p className="mt-1 text-sm text-muted">{t("Next, add your first node.")}</p>
    </div>
  );
}
