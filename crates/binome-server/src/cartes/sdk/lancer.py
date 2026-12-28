"""Lance le back-end d'une carte : son code, puis ses appels, jusqu'à la fin."""

import runpy
import sys
import traceback

import binome

PRINCIPAL = __file__.replace("lancer.py", "principal.py")


def main():
    try:
        runpy.run_path(PRINCIPAL, run_name="__main__")
    except SystemExit:
        raise
    except BaseException as e:
        traceback.print_exc()
        binome._signaler(e)
        sys.exit(1)
    # Le code est fini ; ce qu'il a déclaré continue de répondre.
    binome._attendre()


main()
