import { instantiate } from "./hello.mjs";

export async function verify() {
    let stdout = "", stderr = "";
    const utf8out = new TextDecoder(), utf8err = new TextDecoder();
    const app = await instantiate(undefined, {
        stdout: bytes => { stdout += utf8out.decode(bytes, {stream: true}); },
        stderr: bytes => { stderr += utf8err.decode(bytes, {stream: true}); },
    });
    try {
        const code = app.run();
        stdout += utf8out.decode();
        stderr += utf8err.decode();
        if (code !== 0 || stdout !== "Hello, Carrot!\n" || stderr !== "") {
            throw new Error(JSON.stringify({code, stdout, stderr}));
        }
        const element = document.createElement("span");
        element.id = "carrot-guest-message";
        element.textContent = stdout.trim();
        document.body.append(element);
        return "browser compiler hello passed";
    } finally {
        app.dispose();
    }
}
