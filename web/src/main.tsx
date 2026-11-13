import { StrictMode, lazy, Suspense } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter, Route, Routes } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import "./index.css";
import { MotionConfig } from "motion/react";
import { I18nProvider } from "./lib/i18n";
import { ADMIN_BASE } from "./lib/adminBase";
import { live } from "./lib/live";
import { ConfirmProvider, Spinner, ToastProvider } from "./components/ui";
import { VisitorBadge } from "./components/VisitorBadge";
import Home from "./pages/Home";

const NodeDetail = lazy(() => import("./pages/NodeDetail"));
const Login = lazy(() => import("./pages/Login"));
const Admin = lazy(() => import("./pages/admin/AdminLayout"));
const StatusPage = lazy(() => import("./pages/StatusPage"));
const LatencyOverview = lazy(() => import("./pages/LatencyOverview"));

// Start the realtime connection in parallel with the first render. Any other
// first path segment is a public status page, which polls instead.
if (["", "node", "login", (ADMIN_BASE ?? "/admin").slice(1), "latency"].includes(location.pathname.split("/")[1])) live.start();

const qc = new QueryClient({
  defaultOptions: { queries: { refetchOnWindowFocus: false, retry: 1, staleTime: 10_000 } },
});

function Fallback() {
  return (
    <div className="flex h-screen items-center justify-center">
      <Spinner />
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <MotionConfig reducedMotion="user">
      <QueryClientProvider client={qc}>
        <I18nProvider>
          <ToastProvider>
            <ConfirmProvider>
              <BrowserRouter>
                <Suspense fallback={<Fallback />}>
                  <Routes>
                    <Route path="/" element={<Home />} />
                    <Route path="/node/:uuid" element={<NodeDetail />} />
                    <Route path="/login" element={<Login />} />
                    {ADMIN_BASE && <Route path={`${ADMIN_BASE}/*`} element={<Admin />} />}
                    <Route path="/latency" element={<LatencyOverview />} />
                    <Route path="/:slug" element={<StatusPage />} />
                  </Routes>
                </Suspense>
                <VisitorBadge />
              </BrowserRouter>
            </ConfirmProvider>
          </ToastProvider>
        </I18nProvider>
      </QueryClientProvider>
    </MotionConfig>
  </StrictMode>,
);
