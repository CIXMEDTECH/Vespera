import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarClock } from "lucide-react";
import { api } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { usePanelBase } from "./BadgeSnippet";
import { Button, CopyButton, Input, Modal, Spinner, errorText, useConfirm, useToast } from "./ui";

/** "Calendar": the address of a feed with the day every node expires, to subscribe to in a calendar app. */
export function CalendarLink() {
  const { t, lang } = useI18n();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>
        <CalendarClock className="size-4" />
        {t("Expiry calendar")}
      </Button>
      {open && <Dialog english={lang !== "zh"} onClose={() => setOpen(false)} />}
    </>
  );
}

function Dialog({ english, onClose }: { english: boolean; onClose: () => void }) {
  const { t } = useI18n();
  const toast = useToast();
  const confirm = useConfirm();
  const qc = useQueryClient();
  const base = usePanelBase();
  const q = useQuery({ queryKey: ["calendar"], queryFn: () => api.get<{ path: string | null }>("/api/admin/calendar") });
  const [busy, setBusy] = useState(false);
  const url = q.data?.path ? `${base}${q.data.path}${english ? "?lang=en" : ""}` : null;

  const create = async () => {
    if (url && !(await confirm({ title: t("Make a new address?"), body: t("Calendars subscribed to the current one stop updating."), confirmText: t("Create") }))) return;
    setBusy(true);
    try {
      qc.setQueryData(["calendar"], await api.post("/api/admin/calendar"));
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    try {
      await api.del("/api/admin/calendar");
      qc.setQueryData(["calendar"], { path: null });
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  return (
    <Modal open onClose={onClose} title={t("Expiry calendar")} footer={<Button onClick={onClose}>{t("Close")}</Button>}>
      <div className="space-y-3 text-sm">
        <p className="text-muted">
          {t("Subscribe to this address in your calendar app and every node's expiry date shows up there, with a reminder three days ahead. Nodes that renew automatically repeat each billing cycle.")}
        </p>
        {q.isLoading ? (
          <div className="flex justify-center py-6">
            <Spinner />
          </div>
        ) : url ? (
          <>
            <div className="flex gap-2">
              <Input readOnly value={url} className="min-w-0 font-mono text-xs" onFocus={(e) => e.target.select()} />
              <CopyButton text={url} />
            </div>
            <p className="text-xs text-faint">{t("Anyone with this address can see your nodes' names, prices and expiry dates. Make a new one if it gets out.")}</p>
            <div className="flex gap-2">
              <Button size="sm" loading={busy} onClick={create}>
                {t("New address")}
              </Button>
              <Button size="sm" variant="danger" onClick={remove}>
                {t("Turn off")}
              </Button>
            </div>
          </>
        ) : (
          <Button variant="primary" loading={busy} onClick={create}>
            {t("Create the address")}
          </Button>
        )}
      </div>
    </Modal>
  );
}
