<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  let { width = 176, children }: { width?: number; children: Snippet } = $props();
  let tip: HTMLDivElement;

  onMount(() => {
    const plot = tip.parentElement!;
    const gap = 14;

    // 每次移动只更新提示框的位置。内容由图表在切换数据点时更新。
    function move(event: MouseEvent) {
      const bounds = plot.getBoundingClientRect();
      const x = event.clientX - bounds.left;
      const y = event.clientY - bounds.top;
      const right = bounds.width - width;
      const fitsRight = x + gap <= right;
      const fitsLeft = x >= width + gap;
      const left = fitsRight ? x + gap : fitsLeft ? x - width - gap : Math.min(x - width / 2, right);

      // 窄图表左右都放不下时改用上下方，行数变化时由 CSS 按实际高度约束位置。
      const top = fitsRight || fitsLeft ? y + "px - 50%"
        : y < bounds.height / 2 ? (y + gap) + "px" : (y - gap) + "px - 100%";
      tip.style.transform = `translate3d(${Math.max(0, left)}px, clamp(0px, ${top}, ${bounds.height}px - 100%), 0)`;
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
