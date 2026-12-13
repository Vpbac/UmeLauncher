import { useEffect, useRef, useState } from "react";
import { getAvatarStyle } from "../utils/format";

interface SkinPreviewProps {
  username: string;
  skinDataUrl?: string | null;
  model?: string | null;
  variant?: "body" | "head";
  facing?: "front" | "back";
  size?: number;
  className?: string;
}

export function SkinPreview({
  username,
  skinDataUrl,
  model = "classic",
  variant = "body",
  facing = "front",
  size,
  className = "",
}: SkinPreviewProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [loaded, setLoaded] = useState(false);

  const isSlim = (model ?? "classic").toLowerCase() === "slim";
  const avatar = getAvatarStyle(username || "Player");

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
        const pad = Math.max(1, Math.round(canvas.width * 0.05));
        const inner = canvas.width - pad * 2;
        const headX = facing === "back" ? 24 : 8;
        const hatX = facing === "back" ? 56 : 40;
        ctx.drawImage(img, headX, 8, 8, 8, pad, pad, inner, inner);
        ctx.drawImage(img, hatX, 8, 8, 8, 0, 0, canvas.width, canvas.height);
        setLoaded(true);
        return;
      }

      const s = bodyScale;
      const armW = isSlim ? 3 : 4;
      const leftSlotX = isSlim ? 1 : 0;
      const rightSlotX = 12;

      if (facing === "front") {
        // Head + Hat (front)
        ctx.drawImage(img, 8, 8, 8, 8, 4 * s, 0, 8 * s, 8 * s);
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

        // Torso + Jacket (front)
        ctx.drawImage(img, 20, 20, 8, 12, 4 * s, 8 * s, 8 * s, 12 * s);
        if (isModern64) {
          ctx.drawImage(img, 20, 36, 8, 12, 4 * s, 8 * s, 8 * s, 12 * s);
        }

        // Right Arm (viewer's left)
        ctx.drawImage(img, 44, 20, armW, 12, leftSlotX * s, 8 * s, armW * s, 12 * s);
        if (isModern64) {
          ctx.drawImage(img, 44, 36, armW, 12, leftSlotX * s, 8 * s, armW * s, 12 * s);
        }

        // Left Arm (viewer's right)
        if (isModern64) {
          ctx.drawImage(img, 36, 52, armW, 12, rightSlotX * s, 8 * s, armW * s, 12 * s);
          ctx.drawImage(img, 52, 52, armW, 12, rightSlotX * s, 8 * s, armW * s, 12 * s);
        } else {
          ctx.save();
          ctx.translate((rightSlotX + armW) * s, 8 * s);
          ctx.scale(-1, 1);
          ctx.drawImage(img, 44, 20, armW, 12, 0, 0, armW * s, 12 * s);
          ctx.restore();
        }

        // Right Leg (viewer's left)
        ctx.drawImage(img, 4, 20, 4, 12, 4 * s, 20 * s, 4 * s, 12 * s);
        if (isModern64) {
          ctx.drawImage(img, 4, 36, 4, 12, 4 * s, 20 * s, 4 * s, 12 * s);
        }

        // Left Leg (viewer's right)
        if (isModern64) {
          ctx.drawImage(img, 20, 52, 4, 12, 8 * s, 20 * s, 4 * s, 12 * s);
          ctx.drawImage(img, 4, 52, 4, 12, 8 * s, 20 * s, 4 * s, 12 * s);
        } else {
          ctx.save();
          ctx.translate(12 * s, 20 * s);
          ctx.scale(-1, 1);
          ctx.drawImage(img, 4, 20, 4, 12, 0, 0, 4 * s, 12 * s);
          ctx.restore();
        }
      } else {
        // BACK VIEW
        const rightArmBackU = isSlim ? 51 : 52;
        const leftArmBackU = isSlim ? 43 : 44;
        const leftArmSleeveBackU = isSlim ? 59 : 60;

        // Head + Hat (back)
        ctx.drawImage(img, 24, 8, 8, 8, 4 * s, 0, 8 * s, 8 * s);
        ctx.drawImage(
          img,
          56,
          8,
          8,
          8,
          4 * s - Math.round(s * 0.25),
          0,
          8 * s + Math.round(s * 0.5),
          8 * s + Math.round(s * 0.25)
        );

        // Torso + Jacket (back)
        ctx.drawImage(img, 32, 20, 8, 12, 4 * s, 8 * s, 8 * s, 12 * s);
        if (isModern64) {
          ctx.drawImage(img, 32, 36, 8, 12, 4 * s, 8 * s, 8 * s, 12 * s);
        }

        // Character's Left Arm (viewer's left in back view)
        if (isModern64) {
          ctx.drawImage(img, leftArmBackU, 52, armW, 12, leftSlotX * s, 8 * s, armW * s, 12 * s);
          ctx.drawImage(
            img,
            leftArmSleeveBackU,
            52,
            armW,
            12,
            leftSlotX * s,
            8 * s,
            armW * s,
            12 * s
          );
        } else {
          ctx.save();
          ctx.translate((leftSlotX + armW) * s, 8 * s);
          ctx.scale(-1, 1);
          ctx.drawImage(img, rightArmBackU, 20, armW, 12, 0, 0, armW * s, 12 * s);
          ctx.restore();
        }

        // Character's Right Arm (viewer's right in back view)
        ctx.drawImage(img, rightArmBackU, 20, armW, 12, rightSlotX * s, 8 * s, armW * s, 12 * s);
        if (isModern64) {
          ctx.drawImage(
            img,
            rightArmBackU,
            36,
            armW,
            12,
            rightSlotX * s,
            8 * s,
            armW * s,
            12 * s
          );
        }

        // Character's Left Leg (viewer's left in back view)
        if (isModern64) {
          ctx.drawImage(img, 28, 52, 4, 12, 4 * s, 20 * s, 4 * s, 12 * s);
          ctx.drawImage(img, 12, 52, 4, 12, 4 * s, 20 * s, 4 * s, 12 * s);
        } else {
          ctx.save();
          ctx.translate(8 * s, 20 * s);
          ctx.scale(-1, 1);
          ctx.drawImage(img, 12, 20, 4, 12, 0, 0, 4 * s, 12 * s);
          ctx.restore();
        }

        // Character's Right Leg (viewer's right in back view)
        ctx.drawImage(img, 12, 20, 4, 12, 8 * s, 20 * s, 4 * s, 12 * s);
        if (isModern64) {
          ctx.drawImage(img, 12, 36, 4, 12, 8 * s, 20 * s, 4 * s, 12 * s);
        }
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
  }, [skinDataUrl, isSlim, variant, facing, bodyScale, headPx]);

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
            : "drop-shadow-[0_14px_24px_rgba(0,0,0,0.65)]"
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
            className="rounded-2xl bg-hyper-bg/70 border border-hyper-border/70 flex flex-col items-center justify-center gap-2.5 p-3"
          >
            <div
              className={`w-14 h-14 rounded-xl bg-gradient-to-br ${avatar.gradient} flex flex-col items-center justify-center text-slate-950 font-black text-lg shadow`}
            >
              <span>{avatar.initials}</span>
              <span className="text-[9px] font-bold uppercase -mt-1 opacity-80">
                {isSlim ? "Alex" : "Steve"}
              </span>
            </div>
            <span className="text-[11px] text-slate-500 text-center leading-tight">
              Default {isSlim ? "Slim" : "Classic"} ({facing})
            </span>
          </div>
        ))}
    </div>
  );
}
