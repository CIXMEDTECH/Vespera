import { StrictMode, lazy, Suspense } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter, Route, Routes } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import "./index.css";
import { MotionConfig } from "motion/react";
import { I18nProvider } from "./lib/i18n";
import { live } from "./lib/live";
import { ConfirmProvider, Spinner, ToastProvider } from "./components/ui";
import Home from "./pages/Home";
import NodeDetail from "./pages/NodeDetail";
import Login from "./pages/Login";

const Admin = lazy(() => import("./pages/admin/AdminLayout"));

// Start the realtime connection in parallel with the first render.
live.start();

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
                    <Route path="/admin/*" element={<Admin />} />
                  </Routes>
                </Suspense>
              </BrowserRouter>
            </ConfirmProvider>
          </ToastProvider>
        </I18nProvider>
      </QueryClientProvider>
    </MotionConfig>
  </StrictMode>,
);
