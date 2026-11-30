import usb_cdc

# The application gets its own COM port. The CIRCUITPY drive stays available.
usb_cdc.enable(console=False, data=True)
