# Snapshot provenance

The base is VODKA 0.9.2 with local Vice Meridian changes through R1.17. Upstream authors retain their credits. The snapshot commit records the export only.

The R1.17 engineering notes identify Mandy revision 9315f579 as the reference for the memory policy and ray reconstruction work. Vice Meridian retains the classic renderer. The [Mandy notice at 9315f579](https://github.com/MandyFR/mandy/blob/9315f5793fa1cd5321381f8a4b71ca47beb09cf3/native/NOTICE.md) credits VODKA Continued revision `5f4b424` following Bionov’s larp-more-better work for the reflection infinity handling. It also credits Yotikz for memory accounting and Tequila for copy policy work in the reference renderer.

The export uses the release source allowlist. The launcher build script reads release-names.txt to reconstruct its inventory without embedding replacement shader programs in the Git snapshot. The refreshed R1.17 Full and Update packages carry the matching 184-file shader pack. Its expected fingerprint is `2368ea39ed70fb2c6f4e12965f16099215d3f209ba8ff9193e3a84f54ccba535`. The 16 text binding tables remain build inputs. The rebuild script checks the private VIrage input before invoking Cargo.

Game content, installed runtime DLLs, personal settings, logs, saves, upstream funding and automation files, and the embedded VIrage ZIP are excluded. The prebuilt frontend, local title artwork and third-party notices remain. Review asset permissions and corresponding source requirements before publishing.
