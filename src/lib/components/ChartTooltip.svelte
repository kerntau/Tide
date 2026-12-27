<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  let { width = 176, children }: { width?: number; children: Snippet } = $props();
  let tip: HTMLDivElement;

  function place(bounds: DOMRect, x: number, y: number) {
    const gap = 14;
    const right = bounds.width - width;
    const fitsRight = x + gap <= right;
    const fitsLeft = x >= width + gap;
    const left = fitsRight ? x + gap : fitsLeft ? x - width - gap : Math.min(x - width / 2, right);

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

  onMount(() => {
    const plot = tip.parentElement!;
    function move(event: MouseEvent) {
      const bounds = plot.getBoundingClientRect();
      place(bounds, event.clientX - bounds.left, event.clientY - bounds.top);
    }

    plot.addEventListener("mouseenter", move);
    plot.addEventListener("mousemove", move);
    return () => {
      plot.removeEventListener("mouseenter", move);
      plot.removeEventListener("mousemove", move);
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
