import { useEffect, useRef, useState } from "react";
import { getAvatarStyle } from "../utils/format";

interface SkinPreviewProps {
  username: string;
  skinDataUrl?: string | null;
  model?: string | null;
  variant?: "body" | "head";
  size?: number;
  className?: string;
}

export function SkinPreview({
  username,
  skinDataUrl,
  model = "classic",
  variant = "body",
  size,
  className = "",
}: SkinPreviewProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [loaded, setLoaded] = useState(false);

  const isSlim = (model ?? "classic").toLowerCase() === "slim";
  const avatar = getAvatarStyle(username || "Player");

  // Logical dimensions
  const headPx = size ?? 40;
  const bodyScale = size ? Math.max(2, Math.floor(size / 32)) : 5;
  const canvasWidth = variant === "head" ? headPx : 16 * bodyScale;
  const canvasHeight = variant === "head" ? headPx : 32 * bodyScale;

  useEffect(() => {
    if (!skinDataUrl) {
      setLoaded(false);
      return;
    }

    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) return;
      const canvas = canvasRef.current;
      if (!canvas) return;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;

      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.imageSmoothingEnabled = false;

      const isModern64 = img.height >= 64;

      if (variant === "head") {
        // Head base (8,8,8,8) + Hat overlay (40,8,8,8)
        const pad = Math.max(1, Math.round(canvas.width * 0.05));
        const inner = canvas.width - pad * 2;
        ctx.drawImage(img, 8, 8, 8, 8, pad, pad, inner, inner);
        ctx.drawImage(img, 40, 8, 8, 8, 0, 0, canvas.width, canvas.height);
        setLoaded(true);
        return;
      }

      // Full-body front view in 16x32 Minecraft pixel grid scaled by bodyScale
      const s = bodyScale;
      const armW = isSlim ? 3 : 4;
      const rightArmX = isSlim ? 1 : 0;
      const leftArmX = 12;

      // Head (x=4..12, y=0..8)
      ctx.drawImage(img, 8, 8, 8, 8, 4 * s, 0, 8 * s, 8 * s);
      // Hat overlay slightly expanded for crisp depth
      ctx.drawImage(
        img,
        40,
        8,
        8,
        8,
        4 * s - Math.round(s * 0.25),
        0,
        8 * s + Math.round(s * 0.5),
        8 * s + Math.round(s * 0.25)
      );

      // Torso (x=4..12, y=8..20)
      ctx.drawImage(img, 20, 20, 8, 12, 4 * s, 8 * s, 8 * s, 12 * s);
      if (isModern64) {
        ctx.drawImage(img, 20, 36, 8, 12, 4 * s, 8 * s, 8 * s, 12 * s);
      }

      // Right Arm (viewer's left: x=rightArmX, y=8..20)
      ctx.drawImage(img, 44, 20, armW, 12, rightArmX * s, 8 * s, armW * s, 12 * s);
      if (isModern64) {
        ctx.drawImage(img, 44, 36, armW, 12, rightArmX * s, 8 * s, armW * s, 12 * s);
      }

      // Left Arm (viewer's right: x=12, y=8..20)
      if (isModern64) {
        ctx.drawImage(img, 36, 52, armW, 12, leftArmX * s, 8 * s, armW * s, 12 * s);
        ctx.drawImage(img, 52, 52, armW, 12, leftArmX * s, 8 * s, armW * s, 12 * s);
      } else {
        // Legacy 64x32: mirror right arm
        ctx.save();
        ctx.translate((leftArmX + armW) * s, 8 * s);
        ctx.scale(-1, 1);
        ctx.drawImage(img, 44, 20, armW, 12, 0, 0, armW * s, 12 * s);
        ctx.restore();
      }

      // Right Leg (viewer's left: x=4..8, y=20..32)
      ctx.drawImage(img, 4, 20, 4, 12, 4 * s, 20 * s, 4 * s, 12 * s);
      if (isModern64) {
        ctx.drawImage(img, 4, 36, 4, 12, 4 * s, 20 * s, 4 * s, 12 * s);
      }

      // Left Leg (viewer's right: x=8..12, y=20..32)
      if (isModern64) {
        ctx.drawImage(img, 20, 52, 4, 12, 8 * s, 20 * s, 4 * s, 12 * s);
        ctx.drawImage(img, 4, 52, 4, 12, 8 * s, 20 * s, 4 * s, 12 * s);
      } else {
        // Legacy 64x32: mirror right leg
        ctx.save();
        ctx.translate(12 * s, 20 * s);
        ctx.scale(-1, 1);
        ctx.drawImage(img, 4, 20, 4, 12, 0, 0, 4 * s, 12 * s);
        ctx.restore();
      }

      setLoaded(true);
    };
    img.onerror = () => {
      if (!cancelled) setLoaded(false);
    };
    img.src = skinDataUrl;

    return () => {
      cancelled = true;
    };
  }, [skinDataUrl, isSlim, variant, bodyScale, headPx]);

  const showCanvas = Boolean(skinDataUrl && loaded);

  return (
    <div className={`relative inline-flex items-center justify-center ${className}`}>
      <canvas
        ref={canvasRef}
        width={canvasWidth}
        height={canvasHeight}
        style={{ imageRendering: "pixelated" }}
        className={`${showCanvas ? "" : "hidden"} ${
          variant === "head"
            ? "rounded-lg shadow"
            : "drop-shadow-[0_10px_18px_rgba(0,0,0,0.55)]"
        }`}
      />
      {!showCanvas &&
        (variant === "head" ? (
          <div
            style={{ width: headPx, height: headPx }}
            className={`rounded-lg bg-gradient-to-br ${avatar.gradient} flex items-center justify-center text-slate-950 font-black shadow shrink-0`}
          >
            <span style={{ fontSize: Math.max(10, Math.round(headPx * 0.34)) }}>
              {avatar.initials}
            </span>
          </div>
        ) : (
          <div
            style={{ width: canvasWidth, height: canvasHeight }}
            className="rounded-xl bg-hyper-bg/80 border border-hyper-border/70 flex flex-col items-center justify-center gap-2 p-2"
          >
            <div
              className={`w-12 h-12 rounded-xl bg-gradient-to-br ${avatar.gradient} flex flex-col items-center justify-center text-slate-950 font-black text-base shadow`}
            >
              <span>{avatar.initials}</span>
              <span className="text-[8px] font-bold uppercase -mt-1 opacity-80">
                {isSlim ? "Alex" : "Steve"}
              </span>
            </div>
            <span className="text-[10px] text-slate-500 text-center leading-tight">
              Default {isSlim ? "Slim" : "Classic"}
            </span>
          </div>
        ))}
    </div>
  );
}
