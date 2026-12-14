import React from "react";

interface ErrorBoundaryState {
  hasError: boolean;
  message: string;
  stack: string;
}

export class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  ErrorBoundaryState
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { hasError: false, message: "", stack: "" };
  }

  static getDerivedStateFromError(error: unknown): ErrorBoundaryState {
    const err = error instanceof Error ? error : new Error(String(error));
    return {
      hasError: true,
      message: err.message || "Unknown UI error",
      stack: err.stack || "",
    };
  }

  componentDidCatch(error: unknown, info: React.ErrorInfo) {
    console.error("[UmeLauncher UI ErrorBoundary]", error, info);
  }

  render() {
    if (!this.state.hasError) {
      return this.props.children;
    }

    return (
      <div className="h-screen w-screen bg-hyper-bg text-slate-100 flex items-center justify-center p-6">
        <div className="max-w-xl w-full rounded-2xl bg-hyper-surface border border-rose-500/40 p-6 space-y-4 shadow-2xl">
          <div className="text-lg font-bold text-rose-400">
            UmeLauncher gặp lỗi giao diện
          </div>
          <p className="text-sm text-slate-300 select-text break-words">
            {this.state.message}
          </p>
          {this.state.stack && (
            <pre className="text-[11px] font-mono text-slate-400 bg-hyper-bg/90 border border-hyper-border rounded-xl p-3 max-h-48 overflow-auto select-text whitespace-pre-wrap">
              {this.state.stack}
            </pre>
          )}
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="hc-btn-primary text-xs"
            >
              Tải lại giao diện
            </button>
            <button
              type="button"
              onClick={() => this.setState({ hasError: false, message: "", stack: "" })}
              className="hc-btn-secondary text-xs"
            >
              Thử khôi phục
            </button>
          </div>
        </div>
      </div>
    );
  }
}
