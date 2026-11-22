import type { SVGProps } from "react";

function SaveIcon(props: SVGProps<SVGSVGElement>) {
  return (
    <svg
      viewBox="0 0 24 24"
      width={15}
      height={15}
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      {...props}
    >
      <path d="M5 4h10l4 4v12H5z" />
      <path d="M9 4v4h5V4" />
    </svg>
  );
}

export default SaveIcon;
