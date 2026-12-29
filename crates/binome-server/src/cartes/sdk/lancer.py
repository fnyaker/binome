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
        # Ce qui précède le code de la carte n'apprend rien : sa trace part de lui.
        trace = e.__traceback__
        while trace and trace.tb_frame.f_code.co_filename != PRINCIPAL:
            trace = trace.tb_next
        e = e.with_traceback(trace)
        traceback.print_exception(e)
        binome._signaler(e)
        sys.exit(1)
    # Le code est fini ; ce qu'il a déclaré continue de répondre.
    binome._attendre()


main()
