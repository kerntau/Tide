<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  let { width = 176, children, plot, marker }: {
    width?: number;
    children: Snippet;
    plot?: HTMLElement;
    marker?: number;
  } = $props();
  let tip: HTMLDivElement;

  function place(bounds: DOMRect, x: number, y: number) {
    const gap = 14;
    let right = bounds.width - width;
    if (plot) {
      // 日历悬停时指向对应的周数据点，避免遮住热力图及当前高亮的周。
      const area = plot.getBoundingClientRect();
      if (marker != null) {
        x = area.left - bounds.left + area.width * marker;
        y = area.top - bounds.top + area.height / 2;
      }
      if (area.width >= (width + gap) * 2) right = area.right - bounds.left - width;
    }
    const fitsRight = x + gap <= right;
    const fitsLeft = x >= width + gap;
    const left = Math.min(right, fitsRight ? x + gap : fitsLeft ? x - width - gap : x - width / 2);

    // 窄图表左右都放不下时改用上下方，行数变化时由 CSS 按实际高度约束位置。
    const top = fitsRight || fitsLeft ? y + "px - 50%"
      : y < bounds.height / 2 ? (y + gap) + "px" : (y - gap) + "px - 100%";
    tip.style.transform = `translate3d(${Math.max(0, left)}px, clamp(0px, ${top}, ${bounds.height}px - 100%), 0)`;
  }

  /** 键盘移动时提示框指向当前数据点，鼠标移动时继续跟随指针。 */
  export function aim(fraction: number) {
    const bounds = tip.parentElement!.getBoundingClientRect();
    place(bounds, fraction * bounds.width, bounds.height / 2);
  }

  $effect(() => {
    if (plot && marker != null) aim(marker);
  });

  onMount(() => {
    const container = tip.parentElement!;
    function move(event: MouseEvent) {
      if (marker != null) return;
      const bounds = container.getBoundingClientRect();
      place(bounds, event.clientX - bounds.left, event.clientY - bounds.top);
    }

    container.addEventListener("mouseenter", move);
    container.addEventListener("mousemove", move);
    return () => {
      container.removeEventListener("mouseenter", move);
      container.removeEventListener("mousemove", move);
    };
  });
</script>

<div bind:this={tip} role="tooltip" style:width={width + "px"}>{@render children()}</div>

<style>
  div {
    position: absolute;
    top: 0;
    left: 0;
    z-index: 2;
    pointer-events: none;
    max-width: 100%;
    padding: 10px 12px;
    border-radius: 9px;
    border: 1px solid var(--tide-line);
    box-shadow: 0 4px 16px #101c3017, 0 1px 3px #101c300d;
    background: var(--tide-panel);
    color: var(--tide-secondary);
    font: 400 12px/1.4 var(--tide-font);
    font-variant-numeric: tabular-nums;
  }
  div:empty { display: none; }
</style>
