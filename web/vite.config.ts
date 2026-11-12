import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, gzipSync, constants } from "node:zlib";

/** Write .br and .gz next to compressible build outputs so the server can serve them as-is. */
function precompress(): Plugin {
  return {
    name: "vespera-precompress",
    apply: "build",
    closeBundle() {
      const walk = (dir: string): string[] =>
        readdirSync(dir).flatMap((f) => {
          const p = join(dir, f);
          return statSync(p).isDirectory() ? walk(p) : [p];
        });
      for (const file of walk("dist")) {
        if (!/\.(js|css|html|svg|json|txt|map)$/.test(file)) continue;
        const data = readFileSync(file);
        if (data.length < 1024) continue;
        writeFileSync(`${file}.br`, brotliCompressSync(data, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }));
        writeFileSync(`${file}.gz`, gzipSync(data, { level: 9 }));
      }
    },
  };
}

/** Country flags (country-flag-icons, MIT) served as /flags/XX.svg and loaded only when shown. */
function flags(): Plugin {
  const dir = "node_modules/country-flag-icons/3x2";
  return {
    name: "vespera-flags",
    configureServer(server) {
      server.middlewares.use("/flags", (req, res, next) => {
        const m = /^\/([A-Z]{2})\.svg$/.exec(req.url ?? "");
        if (!m) return next();
        try {
          res.setHeader("content-type", "image/svg+xml");
          res.end(readFileSync(join(dir, `${m[1]}.svg`)));
        } catch {
          res.statusCode = 404;
          res.end();
        }
      });
    },
    generateBundle() {
      for (const f of readdirSync(dir)) {
        if (/^[A-Z]{2}\.svg$/.test(f)) this.emitFile({ type: "asset", fileName: `flags/${f}`, source: readFileSync(join(dir, f)) });
      }
      // MIT: the license travels with the files.
      this.emitFile({ type: "asset", fileName: "flags/LICENSE.txt", source: readFileSync("node_modules/country-flag-icons/LICENSE") });
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), flags(), precompress()],
  server: {
    proxy: {
      "/api": { target: "http://127.0.0.1:25880", ws: true },
    },
  },
  build: {
    target: "es2022",
    chunkSizeWarningLimit: 800,
    rollupOptions: {
      output: {
        // Libraries in chunks of their own: they change far less often than the app,
        // so a new release leaves them in the browser's cache.
        manualChunks(id: string) {
          const pkg = id.match(/node_modules\/((?:@[^/]+\/)?[^/]+)/)?.[1];
          if (!pkg) return;
          if (["react", "react-dom", "react-router", "scheduler"].includes(pkg)) return "react";
          if (["motion", "framer-motion", "motion-dom", "motion-utils"].includes(pkg)) return "motion";
          if (pkg === "uplot") return "uplot";
        },
      },
    },
  },
});
