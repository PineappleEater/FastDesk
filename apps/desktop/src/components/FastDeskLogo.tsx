import { useId } from "react";

interface FastDeskLogoProps {
  size?: number;
  className?: string;
}

export default function FastDeskLogo({
  size = 24,
  className,
}: FastDeskLogoProps) {
  const uid = useId().replace(/:/g, "");
  const planeAId = `${uid}-planeA`;
  const planeBId = `${uid}-planeB`;
  const overlapId = `${uid}-overlap`;
  const edgeId = `${uid}-edge`;
  const planeAShapeId = `${uid}-planeAShape`;
  const planeBShapeId = `${uid}-planeBShape`;
  const clipPlaneAId = `${uid}-clipPlaneA`;

  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 512 512"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <defs>
        <linearGradient
          id={planeAId}
          x1="185"
          y1="60"
          x2="320"
          y2="435"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#2563EB" />
          <stop offset="100%" stopColor="#1D4ED8" />
        </linearGradient>

        <linearGradient
          id={planeBId}
          x1="56"
          y1="320"
          x2="452"
          y2="210"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#38BDF8" />
          <stop offset="100%" stopColor="#0284C7" />
        </linearGradient>

        <linearGradient
          id={overlapId}
          x1="180"
          y1="190"
          x2="340"
          y2="340"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#1E3A8A" />
          <stop offset="100%" stopColor="#0369A1" />
        </linearGradient>

        <linearGradient
          id={edgeId}
          x1="170"
          y1="220"
          x2="335"
          y2="330"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#E0F2FE" stopOpacity="0.55" />
          <stop offset="100%" stopColor="#BAE6FD" stopOpacity="0.12" />
        </linearGradient>

        <path
          id={planeAShapeId}
          d="M 196 64 L 336 130 Q 352 138 349 156 L 304 416 Q 301 434 283 438 L 204 452 Q 184 455 184 435 L 176 80 Q 176 58 196 64 Z"
        />

        <path
          id={planeBShapeId}
          d="M 66 244 L 430 184 Q 450 181 452 201 L 456 266 Q 457 284 439 290 L 152 384 Q 132 390 122 372 L 54 270 Q 44 248 66 244 Z"
        />

        <clipPath id={clipPlaneAId}>
          <use href={`#${planeAShapeId}`} />
        </clipPath>
      </defs>

      <use href={`#${planeAShapeId}`} fill={`url(#${planeAId})`} />
      <use href={`#${planeBShapeId}`} fill={`url(#${planeBId})`} />
      <g clipPath={`url(#${clipPlaneAId})`}>
        <use href={`#${planeBShapeId}`} fill={`url(#${overlapId})`} />
        <use
          href={`#${planeBShapeId}`}
          fill="none"
          stroke={`url(#${edgeId})`}
          strokeWidth="3.5"
        />
      </g>
    </svg>
  );
}
