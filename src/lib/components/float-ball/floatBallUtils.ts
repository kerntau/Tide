import type { FloatBallExpandDirection } from "../../types/index.js";

// ── Constants ──────────────────────────────────────────────────────────

export const BALL_SIZE_CSS_PX = 72;
export const EXPANDED_WIDTH_CSS_PX = 356;
export const EXPAND_MARGIN_CSS_PX = 8;

// ── Formatting helpers ─────────────────────────────────────────────────

/** 本地采样的比率取值为 0 到 1，缺失值与已测得的零区分显示。 */
export function percent(value: number | null | undefined): string {
  return value == null ? "—" : `${(value * 100).toFixed(1)}%`;
}

// ── Expand direction resolution ────────────────────────────────────────

export type FloatBallPositionPayload = {
  x: number;
  y: number;
  anchor?: "top" | "left" | "right" | "bottom" | null;
  expanded?: boolean;
  ballOffsetX?: number;
};

export type MonitorInfo = {
  position: { x: number; y: number };
  size: { width: number; height: number };
  workArea?: {
    position: { x: number; y: number };
    size: { width: number; height: number };
  };
  scaleFactor?: number;
};

export function resolveExpandDirection(
  position: FloatBallPositionPayload,
  monitor: MonitorInfo | null,
  currentDirection: FloatBallExpandDirection,
): FloatBallExpandDirection {
  if (position.anchor === "left") return "right";
  if (position.anchor === "right") return "left";
  if (!monitor) return currentDirection;

  const workArea = monitor.workArea ?? {
    position: monitor.position,
    size: monitor.size,
  };
  const scale = monitor.scaleFactor ?? 1;
  const ballWidth = Math.round(BALL_SIZE_CSS_PX * scale);
  const expandedWidth = Math.round(EXPANDED_WIDTH_CSS_PX * scale);
  const expandMargin = Math.round(EXPAND_MARGIN_CSS_PX * scale);
  const innerLeft = workArea.position.x + expandMargin;
  const innerRight = workArea.position.x + workArea.size.width - expandMargin;
  const roomRight = innerRight - (position.x + expandedWidth);
  const roomLeft = position.x - (expandedWidth - ballWidth) - innerLeft;

  if (currentDirection === "right") {
    if (roomRight >= 0) return "right";
    if (roomLeft >= 0) return "left";
  } else {
    if (roomLeft >= 0) return "left";
    if (roomRight >= 0) return "right";
  }

  if (roomRight > roomLeft) return "right";
  if (roomLeft > roomRight) return "left";
  return currentDirection;
}
