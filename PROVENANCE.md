# Snapshot provenance

The base is VODKA 0.9.2 with local Vice Meridian changes through R1.17. Upstream authors retain their credits. The snapshot commit records the export only.

The R1.17 engineering notes identify Mandy revision 9315f579 as the reference for the memory policy and ray reconstruction work. Vice Meridian retains the classic renderer. Check the archived upstream NOTICE.md and component terms before external distribution.

The export uses the release source allowlist. The launcher build script reads release-names.txt to reconstruct its inventory without shipping replacement shader programs. The 16 text binding tables remain build inputs. The rebuild script checks the private VIrage input before invoking Cargo.

Game content, installed runtime DLLs, personal settings, logs, saves, upstream funding and automation files, and the embedded VIrage ZIP are excluded. The prebuilt frontend, local title artwork and third-party notices remain. Review asset permissions and corresponding source requirements before publishing.
