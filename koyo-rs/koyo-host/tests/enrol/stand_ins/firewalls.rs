//! The firewalls the script knows, as the server's state has them: their stand-ins and what they
//! keep.

use std::path::Path;

use super::{Firewall, State, stand_in};

/// The firewall as the server's state has it, and the program the script changes it with:
/// ufw, which keeps the rules it's given in `ufw-rules`; firewalld, which loads Koyo's zone and
/// policy on a reload, as `zone-loaded` and `policy-loaded`, from where `install` put them; and
/// nftables, whose `nft` lists the ruleset's chains from `chains` and keeps the rules put first in
/// a chain in `nft.<family>.<table>.<chain>`.
pub(super) fn write(root: &Path, state: State) {
    let (bin, calls, kept) = (root.join("bin"), root.join("calls"), root.join("kept"));
    let stand_in = |name: &str, body: &str| stand_in(&bin, &calls, name, body);
    let flag = |name: &str| std::fs::write(kept.join(name), "").unwrap();
    let rules = kept.join("ufw-rules");
    let kept = kept.display();
    match state.firewall {
        Firewall::Absent => {}
        Firewall::Ufw { active } => {
            let status = if active { "active" } else { "inactive" };
            stand_in(
                "ufw",
                &format!(
                    "case $* in\n\
                     status) echo 'Status: {status}' ;;\n\
                     'show added') echo \"Added user rules (see 'ufw status' for running firewall):\"\n\
                     if [ -s '{rules}' ]; then cat '{rules}'; else echo '(None)'; fi ;;\n\
                     'allow in on koyobr0 to any port 53,67,547 proto udp' | \
                     'allow in on koyobr0 to any port 53 proto tcp' | \
                     'route allow in on koyobr0' | 'route allow out on koyobr0')\n\
                     printf 'ufw %s\\n' \"$*\" >>'{rules}'\n\
                     echo 'Rule added'; echo 'Rule added (v6)' ;;\n\
                     *) exit 1 ;;\n\
                     esac\n",
                    rules = rules.display()
                ),
            );
        }
        Firewall::Firewalld => {
            flag("firewalld");
            stand_in(
                "firewall-cmd",
                &format!(
                    "answer() {{ if grep -qF \"$2\" \"$1\" 2>/dev/null; then echo yes; else echo no; exit 1; fi; }}\n\
                     case $* in\n\
                     '--zone=koyo --query-interface=koyobr0') answer '{kept}/zone-loaded' '<interface name=\"koyobr0\"/>' ;;\n\
                     '--policy=koyo-out --query-ingress-zone=koyo') answer '{kept}/policy-loaded' '<ingress-zone name=\"koyo\"/>' ;;\n\
                     --reload)\n\
                     [ ! -e '{kept}/firewalld-zone' ] || cp '{kept}/firewalld-zone' '{kept}/zone-loaded'\n\
                     [ ! -e '{kept}/firewalld-policy' ] || cp '{kept}/firewalld-policy' '{kept}/policy-loaded'\n\
                     echo success ;;\n\
                     *) exit 1 ;;\n\
                     esac\n"
                ),
            );
        }
        Firewall::Nftables(chains) => {
            flag("nftables");
            std::fs::write(root.join("kept/chains"), chains).unwrap();
            stand_in(
                "nft",
                &format!(
                    "case \"$1 $2\" in\n\
                     'list chains') cat '{kept}/chains' ;;\n\
                     'list chain')\n\
                     printf 'table %s %s {{\\n\\tchain %s {{\\n' \"$3\" \"$4\" \"$5\"\n\
                     cat '{kept}/nft.'\"$3.$4.$5\" 2>/dev/null\n\
                     printf '\\t}}\\n}}\\n' ;;\n\
                     'insert rule')\n\
                     rules='{kept}/nft.'\"$3.$4.$5\"\n\
                     {{ printf '\\t\\t%s\\n' \"$6\"; cat \"$rules\" 2>/dev/null; }} >\"$rules.new\"\n\
                     mv \"$rules.new\" \"$rules\" ;;\n\
                     *) exit 1 ;;\n\
                     esac\n"
                ),
            );
        }
    }
}
