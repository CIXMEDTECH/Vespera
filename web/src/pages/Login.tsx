import { useState } from "react";
import { useNavigate } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { KeyRound } from "lucide-react";
import { api, ApiError } from "../lib/api";
import { useSite } from "../lib/hooks";
import { useI18n } from "../lib/i18n";
import { live } from "../lib/live";
import { getPasskey, passkeyCancelled, passkeySupported, type ServerRequest } from "../lib/webauthn";
import { Logo, ThemeLangButtons } from "../components/TopBar";
import { Button, Field, Input } from "../components/ui";

export default function Login() {
  const { t } = useI18n();
  const site = useSite();
  const nav = useNavigate();
  const qc = useQueryClient();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [totp, setTotp] = useState("");
  const [needTotp, setNeedTotp] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const signedIn = async () => {
    // A fully private panel served this page without any of the site: load it for real.
    if (site.data?.strict_private) {
      window.location.assign("/admin");
      return;
    }
    await qc.invalidateQueries();
    live.reconnect();
    nav("/admin");
  };

  const passkey = async () => {
    setBusy(true);
    setError("");
    try {
      const options = await api.post<ServerRequest>("/api/auth/passkey/login/options");
      await api.post("/api/auth/passkey/login/verify", await getPasskey(options));
      await signedIn();
    } catch (err) {
      if (!passkeyCancelled(err)) setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      await api.post("/api/auth/login", { username, password, totp });
      await signedIn();
    } catch (err) {
      if (err instanceof ApiError && err.data.need_totp) {
        setNeedTotp(true);
        if (totp) setError(t("Something went wrong") + ": " + err.message);
      } else {
        setError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex min-h-screen flex-col">
      <div className="flex justify-end gap-1 p-3">
        <ThemeLangButtons />
      </div>
      <div className="flex flex-1 items-center justify-center px-4 pb-24">
        <form onSubmit={submit} className="w-full max-w-sm">
          <div className="mb-7 flex flex-col items-center text-center">
            <Logo className="size-10" />
            <h1 className="mt-4 text-lg font-semibold tracking-tight">{site.data?.site_name ?? "Vespera"}</h1>
            <p className="mt-1 text-sm text-muted">{t("Sign in to manage your servers")}</p>
          </div>
          <div className="space-y-3.5 rounded-xl border border-line bg-panel p-5">
            {!needTotp ? (
              <>
                <Field label={t("Username")}>
                  <Input autoFocus autoComplete="username" value={username} onChange={(e) => setUsername(e.target.value)} />
                </Field>
                <Field label={t("Password")}>
                  <Input type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
                </Field>
              </>
            ) : (
              <Field label={t("Two-factor code")} hint={t("Enter the 6-digit code from your authenticator app")}>
                <Input
                  autoFocus
                  inputMode="numeric"
                  autoComplete="one-time-code"
                  maxLength={8}
                  className="num text-center text-lg tracking-[0.4em]"
                  value={totp}
                  onChange={(e) => setTotp(e.target.value.replace(/\D/g, ""))}
                />
              </Field>
            )}
            {error && <p className="text-xs text-bad">{error}</p>}
            <Button variant="primary" className="w-full" loading={busy} type="submit">
              {t("Sign in")}
            </Button>
            {!needTotp && passkeySupported() && (
              <Button className="w-full" disabled={busy} onClick={passkey}>
                <KeyRound className="size-4" />
                {t("Sign in with a passkey")}
              </Button>
            )}
          </div>
        </form>
      </div>
    </div>
  );
}
