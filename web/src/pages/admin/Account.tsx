import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import QRCode from "qrcode";
import { Route, Routes, useNavigate } from "react-router";
import { KeyRound, ShieldCheck, Trash2 } from "lucide-react";
import { api, type Passkey } from "../../lib/api";
import { ago, dateTime } from "../../lib/format";
import { useMe } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { live } from "../../lib/live";
import { createPasskey, passkeyCancelled, passkeySupported, type ServerCreation } from "../../lib/webauthn";
import { Badge, Button, Card, CardHeader, Code, Field, IconButton, Input, errorText, useConfirm, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";
import { Section, SettingsForm } from "./settings/SettingsForm";

interface SessionRow {
  id: string;
  ip: string;
  user_agent: string;
  created_at: number;
  last_seen: number;
  expires_at: number;
  current: boolean;
}

export default function AccountPage() {
  const { t } = useI18n();
  return (
    <Routes>
      <Route
        index
        element={
          <>
            <PageHeader title={t("Account")} />
            <div className="grid gap-4 lg:grid-cols-2">
              <PasswordCard />
              <TotpCard />
              <PasskeyCard />
            </div>
          </>
        }
      />
      <Route path="sessions" element={<SessionsPage />} />
    </Routes>
  );
}

function PasswordCard() {
  const { t } = useI18n();
  const toast = useToast();
  const me = useMe();
  const qc = useQueryClient();
  const [username, setUsername] = useState("");
  const [oldPw, setOldPw] = useState("");
  const [newPw, setNewPw] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (me.data) setUsername(me.data.username);
  }, [me.data]);
  const save = async () => {
    setBusy(true);
    try {
      await api.post("/api/auth/password", { old_password: oldPw, new_password: newPw, username });
      toast(t("Saved"));
      setOldPw("");
      setNewPw("");
      qc.invalidateQueries({ queryKey: ["me"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card>
      <CardHeader title={t("Change password")} />
      <div className="space-y-3.5 p-5">
        <Field label={t("Username")}>
          <Input value={username} onChange={(e) => setUsername(e.target.value)} />
        </Field>
        <Field label={t("Current password")}>
          <Input type="password" autoComplete="current-password" value={oldPw} onChange={(e) => setOldPw(e.target.value)} />
        </Field>
        <Field label={t("New password")} hint={t("At least 8 characters")}>
          <Input type="password" autoComplete="new-password" value={newPw} onChange={(e) => setNewPw(e.target.value)} />
        </Field>
        <Button variant="primary" loading={busy} disabled={!oldPw || newPw.length < 8} onClick={save}>
          {t("Save")}
        </Button>
      </div>
    </Card>
  );
}

function TotpCard() {
  const { t } = useI18n();
  const toast = useToast();
  const me = useMe();
  const qc = useQueryClient();
  const [setup, setSetup] = useState<{ secret: string; otpauth_url: string } | null>(null);
  const [qr, setQr] = useState("");
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (setup) QRCode.toDataURL(setup.otpauth_url, { margin: 1, width: 200 }).then(setQr);
  }, [setup]);

  const begin = async () => {
    try {
      setSetup(await api.post("/api/auth/2fa/setup"));
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const enable = async () => {
    setBusy(true);
    try {
      await api.post("/api/auth/2fa/enable", { code });
      setSetup(null);
      setCode("");
      qc.invalidateQueries({ queryKey: ["me"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const disable = async () => {
    setBusy(true);
    try {
      await api.post("/api/auth/2fa/disable", { password });
      setPassword("");
      qc.invalidateQueries({ queryKey: ["me"] });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card>
      <CardHeader title={t("Two-factor authentication")} right={me.data?.totp_enabled ? <Badge tone="ok">{t("2FA is on")}</Badge> : undefined} />
      <div className="space-y-3.5 p-5">
        {me.data?.totp_enabled ? (
          <>
            <p className="flex items-center gap-2 text-sm text-muted">
              <ShieldCheck className="size-4 text-ok" />
              {t("2FA is on")}
            </p>
            <Field label={t("Password")}>
              <Input type="password" value={password} onChange={(e) => setPassword(e.target.value)} />
            </Field>
            <Button variant="danger" loading={busy} disabled={!password} onClick={disable}>
              {t("Disable 2FA")}
            </Button>
          </>
        ) : setup ? (
          <>
            <p className="text-sm text-muted">{t("Scan with Google Authenticator, 1Password, etc., then enter the code.")}</p>
            <div className="flex flex-col items-start gap-3 sm:flex-row">
              {qr && <img src={qr} alt="QR" className="size-40 rounded-lg border border-line bg-white p-1" />}
              <div className="min-w-0 flex-1 space-y-3">
                <Code>{setup.secret}</Code>
                <Input
                  inputMode="numeric"
                  maxLength={6}
                  placeholder="123456"
                  className="num tracking-[0.3em]"
                  value={code}
                  onChange={(e) => setCode(e.target.value.replace(/\D/g, ""))}
                />
                <Button variant="primary" loading={busy} disabled={code.length < 6} onClick={enable}>
                  {t("Verify")}
                </Button>
              </div>
            </div>
          </>
        ) : (
          <Button variant="primary" onClick={begin}>
            {t("Enable 2FA")}
          </Button>
        )}
      </div>
    </Card>
  );
}

function PasskeyCard() {
  const { t } = useI18n();
  const toast = useToast();
  const confirm = useConfirm();
  const qc = useQueryClient();
  const keys = useQuery({ queryKey: ["passkeys"], queryFn: () => api.get<Passkey[]>("/api/auth/passkeys") });
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const refresh = () => qc.invalidateQueries({ queryKey: ["passkeys"] });

  const add = async () => {
    setBusy(true);
    try {
      const options = await api.post<ServerCreation>("/api/auth/passkey/register/options", { password });
      const credential = await createPasskey(options);
      await api.post("/api/auth/passkey/register/verify", { name, credential });
      setName("");
      setPassword("");
      refresh();
    } catch (e) {
      if (!passkeyCancelled(e)) toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const remove = async (k: Passkey) => {
    if (!(await confirm({ title: t("Delete passkey"), body: k.name, confirmText: t("Delete"), danger: true }))) return;
    try {
      await api.del(`/api/auth/passkeys/${k.id}`);
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <Card className="lg:col-span-2">
      <CardHeader title={t("Passkeys")} sub={t("Sign in with a fingerprint, face or security key, without a password or 2FA code.")} />
      {!!keys.data?.length && (
        <div className="divide-y divide-line border-b border-line">
          {keys.data.map((k) => (
            <div key={k.id} className="flex items-center gap-3 px-5 py-2.5 text-sm">
              <KeyRound className="size-4 shrink-0 text-faint" />
              <div className="min-w-0 flex-1">
                <div className="truncate font-medium">{k.name}</div>
                <div className="truncate text-xs text-faint">
                  {k.rp_id} · {k.last_used ? t("Used {time}", { time: ago(k.last_used) }) : t("Never used")}
                </div>
              </div>
              <IconButton onClick={() => remove(k)} className="hover:text-bad">
                <Trash2 className="size-4" />
              </IconButton>
            </div>
          ))}
        </div>
      )}
      <div className="p-5">
        {passkeySupported() ? (
          <div className="grid items-end gap-3 sm:grid-cols-[1fr_1fr_auto]">
            <Field label={t("Name")}>
              <Input value={name} placeholder={t("e.g. MacBook")} onChange={(e) => setName(e.target.value)} />
            </Field>
            <Field label={t("Current password")}>
              <Input type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
            </Field>
            <Button variant="primary" loading={busy} disabled={!password} onClick={add}>
              {t("Add passkey")}
            </Button>
          </div>
        ) : (
          <p className="text-sm text-muted">{t("Passkeys need the panel to be opened over HTTPS with a domain name.")}</p>
        )}
      </div>
    </Card>
  );
}

function SessionsPage() {
  const { t } = useI18n();
  const qc = useQueryClient();
  return (
    <SettingsForm title={t("Sessions")} sub={t("Devices signed in to this account.")} onSaved={() => qc.invalidateQueries({ queryKey: ["sessions"] })}>
      {(d, set) => (
        <>
          <Section title={t("Session policy")}>
            <Field label={t("Stay signed in (hours)")} hint={t("A session ends after this long without activity. 720 hours is 30 days.")}>
              <Input type="number" min={1} max={8760} value={d.session_ttl_hours} onChange={(e) => set("session_ttl_hours", Number(e.target.value))} />
            </Field>
            <Field label={t("Maximum sessions")} hint={t("Signing in past the limit ends the least recently used session. 0 means no limit.")}>
              <Input type="number" min={0} max={100} value={d.session_max} onChange={(e) => set("session_max", Number(e.target.value))} />
            </Field>
          </Section>
          <SessionsCard />
        </>
      )}
    </SettingsForm>
  );
}

function SessionsCard() {
  const { t } = useI18n();
  const toast = useToast();
  const confirm = useConfirm();
  const nav = useNavigate();
  const qc = useQueryClient();
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: () => api.get<SessionRow[]>("/api/admin/sessions") });
  const refresh = () => qc.invalidateQueries({ queryKey: ["sessions"] });
  const others = (sessions.data ?? []).filter((s) => !s.current).length;
  const revoke = async (id: string) => {
    try {
      await api.del(`/api/admin/sessions/${id}`);
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const revokeOthers = async () => {
    if (!(await confirm({ title: t("Revoke all other sessions"), body: t("Every other device will be signed out."), confirmText: t("Revoke"), danger: true }))) return;
    try {
      await api.del("/api/admin/sessions");
      refresh();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  const signOut = async () => {
    try {
      await api.post("/api/auth/logout");
      await qc.invalidateQueries();
      live.reconnect();
      nav("/");
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  return (
    <Card>
      <CardHeader
        title={t("Sessions")}
        right={
          others > 0 ? (
            <Button size="sm" onClick={revokeOthers}>
              {t("Revoke all other sessions")}
            </Button>
          ) : undefined
        }
      />
      <div className="divide-y divide-line">
        {(sessions.data ?? []).map((s) => (
          <div key={s.id} className="flex items-center gap-3 px-5 py-3 text-sm">
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="font-mono text-xs">{s.ip || "–"}</span>
                {s.current && <Badge tone="ok">{t("This device")}</Badge>}
              </div>
              <div className="mt-0.5 truncate text-xs text-faint" title={s.user_agent}>
                {s.user_agent}
              </div>
            </div>
            <div className="num text-right text-xs text-muted">
              <div>{ago(s.last_seen)}</div>
              <div className="text-faint">
                {t("Created")} {dateTime(s.created_at).slice(0, 10)}
              </div>
              <div className="text-faint">
                {t("Expires")} {dateTime(s.expires_at).slice(0, 10)}
              </div>
            </div>
            {s.current ? (
              <Button size="sm" variant="ghost" onClick={signOut}>
                {t("Sign out")}
              </Button>
            ) : (
              <Button size="sm" variant="ghost" onClick={() => revoke(s.id)}>
                {t("Revoke")}
              </Button>
            )}
          </div>
        ))}
      </div>
    </Card>
  );
}
