import { Navigate, Route, Routes } from "react-router";
import { useI18n } from "../../../lib/i18n";
import { PageHeader } from "../AdminLayout";
import Channels from "./Channels";
import LoadAlerts from "./LoadAlerts";
import Rules from "./Rules";
import Ssh from "./Ssh";
import TrafficReports from "./TrafficReports";

/** Notifications: channels, rules, load alerts, traffic reports and the SSH login history. */
export default function Notify() {
  const { t } = useI18n();
  return (
    <Routes>
      <Route index element={<Navigate to="channels" replace />} />
      <Route path="channels" element={<Channels />} />
      <Route path="rules" element={<Rules />} />
      <Route path="load" element={<LoadAlerts />} />
      <Route path="reports" element={<TrafficReports />} />
      <Route
        path="ssh"
        element={
          <>
            <PageHeader title={t("SSH logins")} sub={t("Logins and failed attempts reported by the agents.")} />
            <Ssh />
          </>
        }
      />
      <Route path="*" element={<Navigate to="channels" replace />} />
    </Routes>
  );
}
