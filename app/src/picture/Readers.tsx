import { useState } from "react";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { Modal } from "../Modal";
import { addPoseModel, downloadPoseModel, fetchLicense, removePoseModel, type PoseInfo } from "./pictures";

/** Pose models the user adds themselves. None come with the program. */
export function Readers({ models, onChange, onClose }: { models: PoseInfo[]; onChange: () => void; onClose: () => void }) {
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [licenseUrl, setLicenseUrl] = useState("");
  const [license, setLicense] = useState<string | null>(null);
  const [agreed, setAgreed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState<PoseInfo | null>(null);

  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const done = () => {
    setName("");
    setUrl("");
    setLicenseUrl("");
    setLicense(null);
    setAgreed(false);
    onChange();
  };

  return (
    <Modal title="Added readers" onClose={busy ? () => {} : onClose}>
      <p className="hint">
        The built-in reader works by itself. If you have a pose model you prefer, you can add it to find the key points: ONNX files for one person with the 17 COCO points (such as MoveNet, ViTPose, HRNet
        or RTMPose). Check that its licence allows what you want to do with it.
      </p>
      {models.map((m) => (
        <div className="reader-row" key={m.id}>
          <span title={m.source}>{m.name}</span>
          <button className="small ghost" onClick={() => setReading(reading?.id === m.id ? null : m)}>
            Licence
          </button>
          <button
            className="small ghost"
            disabled={busy}
            onClick={() =>
              run(async () => {
                if (!(await ask(`Remove "${m.name}" from this computer?`, { title: "Remove reader", kind: "warning" }))) return;
                await removePoseModel(m.id);
                onChange();
              })
            }
          >
            Remove
          </button>
        </div>
      ))}
      {reading && <pre className="license">{reading.license}</pre>}

      <label className="field">
        <span>Name</span>
        <input value={name} maxLength={100} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="field">
        <span>Link to its licence, as plain text</span>
        <div className="folder-row">
          <input value={licenseUrl} placeholder="https://…" onChange={(e) => (setLicenseUrl(e.target.value), setLicense(null), setAgreed(false))} />
          <button className="small ghost" disabled={busy || !licenseUrl.startsWith("https://")} onClick={() => run(async () => setLicense(await fetchLicense(licenseUrl)))}>
            Show
          </button>
        </div>
      </label>
      {license !== null && (
        <>
          <pre className="license">{license}</pre>
          <label className="check">
            <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} />
            I have read this licence and accept it
          </label>
        </>
      )}
      <label className="field">
        <span>Link to the .onnx file (or add a file you already have)</span>
        <input value={url} placeholder="https://…" onChange={(e) => setUrl(e.target.value)} />
      </label>
      {error && <p className="field-error">{error}</p>}
      <div className="modal-actions">
        {busy && <span className="busy">Working…</span>}
        <button className="ghost" disabled={busy} onClick={onClose}>
          Close
        </button>
        <button
          className="ghost"
          disabled={busy || !name.trim()}
          onClick={() =>
            run(async () => {
              const path = await open({ title: "Add a reader", filters: [{ name: "ONNX model", extensions: ["onnx"] }] });
              if (typeof path !== "string") return;
              await addPoseModel(path, name, license ?? "Added from a file on this computer; see where you got it for its licence.");
              done();
            })
          }
        >
          Add a file…
        </button>
        <button
          disabled={busy || !name.trim() || !agreed || !url.startsWith("https://")}
          onClick={() =>
            run(async () => {
              await downloadPoseModel(url, name, license!);
              done();
            })
          }
        >
          Download
        </button>
      </div>
    </Modal>
  );
}
