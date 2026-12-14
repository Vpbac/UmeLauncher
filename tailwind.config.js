/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  darkMode: "class",
  theme: {
    extend: {
      colors: {
        hyper: {
          // These surfaces are driven by CSS variables so the UI opacity slider can
          // make the whole interface translucent over a custom background image.
          bg: "rgb(var(--hc-bg-rgb) / calc(<alpha-value> * var(--ui-alpha, 1)))",
          surface: "rgb(var(--hc-surface-rgb) / calc(<alpha-value> * var(--ui-alpha, 1)))",
          panel: "rgb(var(--hc-panel-rgb) / calc(<alpha-value> * var(--ui-alpha, 1)))",
          border: "rgb(var(--hc-border-rgb) / calc(<alpha-value> * var(--ui-alpha, 1)))",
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
