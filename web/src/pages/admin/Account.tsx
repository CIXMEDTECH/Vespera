import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import QRCode from "qrcode";
import { Route, Routes } from "react-router";
import { ShieldCheck } from "lucide-react";
import { api } from "../../lib/api";
import { ago, dateTime } from "../../lib/format";
import { useMe } from "../../lib/hooks";
import { useI18n } from "../../lib/i18n";
import { Badge, Button, Card, CardHeader, Code, Field, Input, errorText, useToast } from "../../components/ui";
import { PageHeader } from "./AdminLayout";

interface SessionRow {
  id: string;
  ip: string;
  user_agent: string;
  created_at: number;
  last_seen: number;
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
            </div>
          </>
        }
      />
      <Route
        path="sessions"
        element={
          <>
            <PageHeader title={t("Sessions")} sub={t("Devices signed in to this account.")} />
            <SessionsCard />
          </>
        }
      />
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

function SessionsCard() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: () => api.get<SessionRow[]>("/api/admin/sessions") });
  const revoke = async (id: string) => {
    await api.del(`/api/admin/sessions/${id}`);
    qc.invalidateQueries({ queryKey: ["sessions"] });
  };
  return (
    <Card>
      <CardHeader title={t("Sessions")} />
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
            </div>
            {!s.current && (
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
