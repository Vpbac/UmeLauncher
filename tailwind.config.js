/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  darkMode: "class",
  theme: {
    extend: {
      colors: {
        hyper: {
          bg: "#090b10",
          surface: "#111520",
          panel: "#161b29",
          border: "#232b3e",
          accent: "#10b981",
          accentHover: "#059669",
          cyan: "#06b6d4",
          purple: "#8b5cf6",
          danger: "#ef4444",
          warning: "#f59e0b",
        },
      },
      fontFamily: {
        sans: ["Inter", "system-ui", "-apple-system", "sans-serif"],
        mono: ["JetBrains Mono", "Fira Code", "Consolas", "monospace"],
      },
      boxShadow: {
        glow: "0 0 20px rgba(16, 185, 129, 0.25)",
        "glow-cyan": "0 0 20px rgba(6, 182, 212, 0.25)",
      },
    },
  },
  plugins: [],
};
