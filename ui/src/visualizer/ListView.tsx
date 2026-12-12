import type { ListStep } from "./list";

export function ListView({ step }: { step: ListStep }) {
  return (
    <div className="list-view">
      <ol className="list-chain" aria-label="Linked list">
        {step.nodes.map((node, i) => (
          <li key={node.id} className={node.id === step.current ? "node node-current" : "node"}>
            <span className="node-tag">
              {i === 0 ? "head, " : ""}position {i}
            </span>
            <span className="node-box">
              <span className="node-value">{node.value}</span>
            </span>
            <span className="node-mark">{node.id === step.current ? "Looking here" : ""}</span>
          </li>
        ))}
        <li className="node-null">{step.nodes.length === 0 ? "head: null (empty)" : "null"}</li>
      </ol>
      {step.detached !== null && (
        <p className="node-detached">
          <span>Not linked</span>
          <span className="node-box">
            <span className="node-value">{step.detached.value}</span>
          </span>
        </p>
      )}
    </div>
  );
}
