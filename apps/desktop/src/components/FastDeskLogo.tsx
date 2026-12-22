// Use the shared SVG without introducing duplicate gradient IDs into the DOM.
const mark = new URL("../../../../assets/logo/fastdesk-mark.svg", import.meta.url).href;

export default function FastDeskLogo({ size = 24, className }: { size?: number; className?: string }) {
  return <img src={mark} width={size} height={size} className={className} alt="" draggable={false} />;
}
