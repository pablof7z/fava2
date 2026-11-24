# Showing an unused operation can become a reason to keep it

Pablo warned that the lack of a caller in this repository cannot by itself tell us whether
an operation is useful in a library. The product specification turns that criterion into
an instruction to give an unused public operation an end-to-end example. The same sentence
says a test cannot justify keeping an operation. Those two instructions can give a reviewer
opposite answers if an example is written solely to preserve an existing method.
[Product rule](../../docs/specs/product.md#rules-every-area-follows) ·
[Original library-caller context](../../docs/specs/product.md#fava2) ·
[Example coverage goal](../../docs/specs/e2e-apps.md#public-api-coverage)

**Advice.** Start by identifying a meaningful workflow the caller needs. Keep the public
operation if it is the right way to serve that workflow, and give the workflow a proper example.
If two paths serve the same need, keep the sounder one and remove the other. An example helps
prove the chosen design.
